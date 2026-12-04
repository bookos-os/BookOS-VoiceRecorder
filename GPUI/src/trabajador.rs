use crate::{
    audio::{Grabando, Reproductor},
    biblioteca::{Ajustes, Biblioteca, Grabacion, Metadatos},
    transcripcion,
};
use serde_json::json;
use std::{
    path::PathBuf,
    process::Command,
    sync::mpsc::{self, Receiver, Sender},
    thread::JoinHandle,
    time::{Duration, Instant},
};

pub enum Orden {
    Refrescar,
    Iniciar,
    Pausar,
    Finalizar,
    Guardar(String),
    Descartar,
    Abrir(String),
    Reproducir,
    Buscar(u64),
    Ajustes(Ajustes),
    Meta(String, Metadatos),
    Renombrar(String, String),
    Borrar(String),
    Transcribir(String),
    ElegirModelo,
    MostrarCarpeta,
    Cerrar,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fase {
    Inactiva,
    CuentaAtras(u8),
    Grabando,
    Pausada,
    SinGuardar,
}
pub struct Instantanea {
    pub fase: Fase,
    pub transcurrido: u64,
    pub nivel: f32,
    pub reproduciendo: bool,
    pub posicion: u64,
    pub duracion: u64,
}
pub enum Evento {
    Biblioteca(
        Vec<Grabacion>,
        Ajustes,
        Vec<(String, String)>,
        Vec<transcripcion::Motor>,
    ),
    Estado(Instantanea),
    Guardada(String),
    Meta(String, Metadatos),
    Error(String),
    Ocupado(bool),
}
pub struct Motor {
    pub ordenes: Sender<Orden>,
    pub eventos: Option<Receiver<Evento>>,
    hilo: Option<JoinHandle<()>>,
}
impl Motor {
    pub fn nuevo() -> Self {
        let (ordenes, receptor) = mpsc::channel();
        let (emisor, eventos) = mpsc::channel();
        let errores = emisor.clone();
        let hilo = std::thread::spawn(move || {
            if let Err(e) = trabajar(receptor, emisor) {
                let _ = errores.send(Evento::Error(e));
            }
        });
        Self {
            ordenes,
            eventos: Some(eventos),
            hilo: Some(hilo),
        }
    }
}
impl Drop for Motor {
    fn drop(&mut self) {
        let _ = self.ordenes.send(Orden::Cerrar);
        if let Some(hilo) = self.hilo.take()
            && hilo.join().is_err()
        {
            eprintln!("El trabajador de audio terminó inesperadamente");
        }
    }
}
fn nombre() -> String {
    gst::glib::DateTime::now_local()
        .and_then(|d| d.format("Grabación %Y-%m-%d %H-%M-%S"))
        .map(|s| s.to_string())
        .unwrap_or_else(|_| "Grabación".into())
}
fn microfonos() -> Result<Vec<(String, String)>, String> {
    let salida = Command::new("pactl")
        .args(["-f", "json", "list", "sources"])
        .output()
        .map_err(|e| e.to_string())?;
    if !salida.status.success() {
        return Err(String::from_utf8_lossy(&salida.stderr).into_owned());
    }
    let fuentes: Vec<serde_json::Value> =
        serde_json::from_slice(&salida.stdout).map_err(|e| e.to_string())?;
    let mut lista = vec![("default".into(), "Predeterminado".into())];
    lista.extend(fuentes.into_iter().filter_map(|s| {
        let nombre = s["name"].as_str()?;
        if nombre.ends_with(".monitor") {
            return None;
        }
        Some((
            nombre.to_owned(),
            s["description"].as_str().unwrap_or(nombre).to_owned(),
        ))
    }));
    Ok(lista)
}
fn dispositivo<'a>(ajustes: &'a Ajustes, micros: &[(String, String)]) -> &'a str {
    if micros.iter().any(|(id, _)| id == &ajustes.microfono) {
        &ajustes.microfono
    } else {
        "default"
    }
}

fn refrescar(
    b: &Biblioteca,
    tx: &Sender<Evento>,
    micros: &[(String, String)],
) -> Result<(), String> {
    tx.send(Evento::Biblioteca(
        b.listar()?,
        b.ajustes(),
        micros.to_vec(),
        transcripcion::motores(),
    ))
    .map_err(|e| e.to_string())
}
fn elegir_modelo() -> Result<Option<String>, String> {
    let ruta = std::env::temp_dir().join(format!("grabadora-modelo-{}.txt", std::process::id()));
    let estado = Command::new("bookos-explorer")
        .arg("--bookos-portal")
        .arg(&ruta)
        .args([
            "--pick-mode",
            "open",
            "--pick-title",
            "Seleccionar modelo de transcripción",
        ])
        .status()
        .map_err(|e| e.to_string())?;
    let contenido = match std::fs::read_to_string(&ruta) {
        Ok(s) => Some(s),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.to_string()),
    };
    if ruta.exists() {
        std::fs::remove_file(ruta).map_err(|e| e.to_string())?;
    }
    if !estado.success() {
        return Err(format!("No se pudo abrir el selector: {estado}"));
    }
    Ok(contenido.and_then(|s| s.lines().next().map(str::to_owned)))
}
fn trabajar(rx: Receiver<Orden>, tx: Sender<Evento>) -> Result<(), String> {
    let mut b = Biblioteca::nueva()?;
    let mut ajustes = b.ajustes();
    let micros = match microfonos() {
        Ok(m) => m,
        Err(e) => {
            let _ = tx.send(Evento::Error(e));
            vec![("default".into(), "Predeterminado".into())]
        }
    };
    let mut grabando = Grabando::nueva();
    let mut reproductor = Reproductor::nuevo()?;
    reproductor.velocidad = ajustes.velocidad;
    reproductor.repetir = ajustes.repetir;
    let mut pendiente: Option<PathBuf> = None;
    let mut cuenta: Option<Instant> = None;
    let mut ultimo_aviso = Instant::now();
    let mut isla_publicada = false;
    let conexion = zbus::blocking::Connection::session().ok();
    let (acciones_tx, acciones) = mpsc::channel();
    if let Some(conn) = conexion.clone() {
        std::thread::spawn(move || {
            if let Ok(p) = zbus::blocking::Proxy::new(
                &conn,
                "org.bookos.Desktop",
                "/org/bookos/Desktop",
                "org.bookos.Desktop",
            ) && let Ok(mensajes) = p.receive_signal("ActivityAction")
            {
                for mensaje in mensajes {
                    if let Ok((app, accion, _)) =
                        mensaje.body().deserialize::<(String, String, String)>()
                        && app == "com.bookos.voicerecorder"
                        && acciones_tx.send(accion).is_err()
                    {
                        break;
                    }
                }
            }
        });
    }
    refrescar(&b, &tx, &micros)?;
    loop {
        let orden = match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(o) => Some(o),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            Err(mpsc::RecvTimeoutError::Disconnected) => Some(Orden::Cerrar),
        };
        let orden = orden.or_else(|| {
            acciones.try_recv().ok().and_then(|a| match a.as_str() {
                "pause" | "resume" => Some(Orden::Pausar),
                "stop" => Some(Orden::Finalizar),
                _ => None,
            })
        });
        let cerrar = matches!(orden, Some(Orden::Cerrar));
        let resultado = (|| -> Result<(), String> {
            if let Some(orden) = orden {
                match orden {
                    Orden::Refrescar => refrescar(&b, &tx, &micros)?,
                    Orden::Iniciar => {
                        if cuenta.is_some()
                            || !matches!(grabando, Grabando::Inactiva)
                            || pendiente.is_some()
                        {
                            return Err("Termina la grabación actual antes de iniciar otra".into());
                        }
                        reproductor.parar()?;
                        if ajustes.cuenta_atras {
                            cuenta = Some(Instant::now() + Duration::from_secs(3));
                        } else {
                            grabando.iniciar(
                                &b.carpeta,
                                dispositivo(&ajustes, &micros),
                                &ajustes.calidad,
                            )?;
                        }
                    }
                    Orden::Pausar => grabando.alternar()?,
                    Orden::Finalizar | Orden::Cerrar => {
                        cuenta = None;
                        if let Some(ruta) = grabando.finalizar()? {
                            pendiente = Some(ruta);
                        }
                        if (ajustes.autoguardar || cerrar)
                            && let Some(ruta) = &pendiente
                        {
                            let guardada = b.guardar_audio(ruta, &nombre())?;
                            pendiente = None;
                            let _ = tx.send(Evento::Guardada(guardada));
                            refrescar(&b, &tx, &micros)?;
                        }
                    }
                    Orden::Guardar(nombre) => {
                        let ruta = pendiente.as_ref().ok_or("No hay una grabación pendiente")?;
                        let guardada = b.guardar_audio(ruta, &nombre)?;
                        pendiente = None;
                        let _ = tx.send(Evento::Guardada(guardada));
                        refrescar(&b, &tx, &micros)?;
                    }
                    Orden::Descartar => {
                        cuenta = None;
                        if let Some(ruta) = grabando.finalizar()? {
                            pendiente = Some(ruta);
                        }
                        if let Some(ruta) = pendiente.take() {
                            std::fs::remove_file(ruta).map_err(|e| e.to_string())?;
                        }
                    }
                    Orden::Abrir(ruta) => reproductor.abrir(&b.comprobar_ruta(&ruta)?)?,
                    Orden::Reproducir => reproductor.alternar()?,
                    Orden::Buscar(ms) => reproductor.buscar(ms)?,
                    Orden::Ajustes(nuevos) => {
                        reproductor.velocidad = nuevos.velocidad;
                        reproductor.repetir = nuevos.repetir;
                        if reproductor.duracion() > 0 {
                            reproductor.buscar(reproductor.posicion())?;
                        }
                        b.guardar_ajustes(nuevos.clone())?;
                        ajustes = nuevos;
                        refrescar(&b, &tx, &micros)?;
                    }
                    Orden::Meta(ruta, meta) => {
                        b.guardar_meta(&ruta, meta)?;
                        refrescar(&b, &tx, &micros)?;
                    }
                    Orden::Renombrar(ruta, nombre) => {
                        reproductor.parar()?;
                        let nueva = b.renombrar(&ruta, &nombre)?;
                        let _ = tx.send(Evento::Guardada(nueva));
                        refrescar(&b, &tx, &micros)?;
                    }
                    Orden::Borrar(ruta) => {
                        reproductor.parar()?;
                        b.borrar(&ruta)?;
                        refrescar(&b, &tx, &micros)?;
                    }
                    Orden::Transcribir(ruta) => {
                        if !matches!(grabando, Grabando::Inactiva) {
                            return Err("Finaliza la captura antes de transcribir".into());
                        }
                        b.comprobar_ruta(&ruta)?;
                        let _ = tx.send(Evento::Ocupado(true));
                        let resultado = transcripcion::transcribir(
                            ruta.clone(),
                            ajustes.motor.clone(),
                            ajustes.modelo.clone(),
                            ajustes.idioma_transcripcion.clone(),
                        );
                        let _ = tx.send(Evento::Ocupado(false));
                        let texto = resultado?;
                        let mut meta = b
                            .listar()?
                            .into_iter()
                            .find(|g| g.ruta == ruta)
                            .ok_or("La grabación ya no existe")?
                            .meta;
                        meta.transcripcion = texto;
                        b.guardar_meta(&ruta, meta.clone())?;
                        let _ = tx.send(Evento::Meta(ruta, meta));
                        refrescar(&b, &tx, &micros)?;
                    }
                    Orden::ElegirModelo => {
                        if let Some(modelo) = elegir_modelo()? {
                            ajustes.modelo = modelo;
                            b.guardar_ajustes(ajustes.clone())?;
                            refrescar(&b, &tx, &micros)?;
                        }
                    }
                    Orden::MostrarCarpeta => {
                        let estado = Command::new("xdg-open")
                            .arg(&b.carpeta)
                            .status()
                            .map_err(|e| e.to_string())?;
                        if !estado.success() {
                            return Err(format!("No se pudo abrir la carpeta: {estado}"));
                        }
                    }
                }
            }
            if cuenta.is_some_and(|fin| Instant::now() >= fin) {
                cuenta = None;
                grabando.iniciar(&b.carpeta, dispositivo(&ajustes, &micros), &ajustes.calidad)?;
            }
            if let Err(e) = grabando.comprobar() {
                match grabando.finalizar() {
                    Ok(Some(ruta)) => pendiente = Some(ruta),
                    Ok(None) => (),
                    Err(cierre) => return Err(format!("{e}\n{cierre}")),
                }
                return Err(e);
            }
            reproductor.comprobar()?;
            Ok(())
        })();
        if let Err(e) = resultado {
            cuenta = None;
            let _ = tx.send(Evento::Error(e));
        }
        let fase = if let Some(fin) = cuenta {
            Fase::CuentaAtras(fin.saturating_duration_since(Instant::now()).as_secs() as u8 + 1)
        } else if pendiente.is_some() {
            Fase::SinGuardar
        } else {
            match grabando {
                Grabando::Inactiva => Fase::Inactiva,
                Grabando::Activa(_) => Fase::Grabando,
                Grabando::Pausada(_) => Fase::Pausada,
            }
        };
        let ms = grabando.tiempo().as_millis() as u64;
        if ultimo_aviso.elapsed() >= Duration::from_millis(450) || cerrar {
            if let Some(conn) = &conexion
                && let Ok(proxy) = zbus::blocking::Proxy::new(
                    conn,
                    "org.bookos.Desktop",
                    "/org/bookos/Desktop",
                    "org.bookos.Desktop",
                )
            {
                let activa = matches!(fase, Fase::Grabando | Fase::Pausada);
                let r = if activa {
                    let ingles = crate::ingles();
                    let titulo = match (fase == Fase::Pausada, ingles) {
                        (true, true) => "Recording paused",
                        (false, true) => "Recording",
                        (true, false) => "Grabación en pausa",
                        (false, false) => "Grabando",
                    };
                    let estado = json!({"activo":fase == Fase::Grabando,"pausado":fase == Fase::Pausada,"titulo":titulo,"subtitulo":if ingles {"Voice Recorder"} else {"Grabadora de voz"},"posicion_ms":ms,"nivel":grabando.nivel()});
                    proxy.call::<_, _, bool>(
                        "PublishActivity",
                        &("com.bookos.voicerecorder", "recorder", estado.to_string()),
                    )
                } else if isla_publicada {
                    proxy.call::<_, _, bool>("CloseActivity", &("com.bookos.voicerecorder",))
                } else {
                    Ok(false)
                };
                match r {
                    Ok(aceptada) => isla_publicada = activa && aceptada,
                    Err(e) => eprintln!("Isla de grabación: {e}"),
                }
            }
            ultimo_aviso = Instant::now();
        }
        let _ = tx.send(Evento::Estado(Instantanea {
            fase,
            transcurrido: ms,
            nivel: grabando.nivel(),
            reproduciendo: reproductor.activo,
            posicion: reproductor.posicion(),
            duracion: reproductor.duracion(),
        }));
        if cerrar {
            return Ok(());
        }
    }
}
