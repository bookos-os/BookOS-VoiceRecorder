use gst::prelude::*;
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

type Resultado<T> = Result<T, String>;

enum Fin {
    Completa,
    Fallo,
}
pub struct Captura {
    fin: Option<Fin>,
    tuberia: gst::Pipeline,
    pub ruta: PathBuf,
    inicio: Instant,
    acumulado: Duration,
    pub nivel: f32,
}
pub enum Grabando {
    Inactiva,
    Activa(Captura),
    Pausada(Captura),
}
impl Grabando {
    pub fn nueva() -> Self {
        Self::Inactiva
    }
    pub fn iniciar(&mut self, carpeta: &Path, dispositivo: &str, calidad: &str) -> Resultado<()> {
        if !matches!(self, Self::Inactiva) {
            return Err("Ya hay una grabación en curso".into());
        }
        let fuente = if cfg!(feature = "pruebas-ui")
            && std::env::var_os("BOOKOS_GRABADORA_AUDIO_PRUEBA").is_some()
        {
            "audiotestsrc is-live=true wave=sine name=microfono"
        } else {
            "pulsesrc name=microfono"
        };
        self.iniciar_con_fuente(carpeta, dispositivo, calidad, fuente)
    }
    fn iniciar_con_fuente(
        &mut self,
        carpeta: &Path,
        dispositivo: &str,
        calidad: &str,
        fuente: &str,
    ) -> Resultado<()> {
        gst::init().map_err(|e| e.to_string())?;
        let tuberia = gst::parse_launch(&format!("{fuente} ! audioconvert ! audioresample ! audio/x-raw,rate=48000,channels=1 ! level name=nivel interval=50000000 post-messages=true ! opusenc name=codificador ! oggmux ! filesink name=archivo"))
            .map_err(|e| e.to_string())?.downcast::<gst::Pipeline>().map_err(|_| "La captura no es una tubería")?;
        if !dispositivo.is_empty() && dispositivo != "default" && fuente.starts_with("pulsesrc") {
            tuberia
                .by_name("microfono")
                .expect("la descripción contiene microfono")
                .set_property("device", dispositivo);
        }
        let bitrate: i32 = match calidad {
            "low" => 64000,
            "high" => 128000,
            _ => 96000,
        };
        tuberia
            .by_name("codificador")
            .expect("la descripción contiene codificador")
            .set_property("bitrate", bitrate);
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos();
        let ruta = carpeta.join(format!(".grabando-{}-{nonce}.ogg", std::process::id()));
        tuberia
            .by_name("archivo")
            .expect("la descripción contiene archivo")
            .set_property("location", ruta.to_str().ok_or("Ruta no UTF-8")?);
        if let Err(e) = tuberia.set_state(gst::State::Playing) {
            let _ = tuberia.set_state(gst::State::Null);
            return Err(e.to_string());
        }
        *self = Self::Activa(Captura {
            fin: None,
            tuberia,
            ruta,
            inicio: Instant::now(),
            acumulado: Duration::ZERO,
            nivel: 0.,
        });
        Ok(())
    }
    pub fn alternar(&mut self) -> Resultado<()> {
        let previo = std::mem::replace(self, Self::Inactiva);
        *self = match previo {
            Self::Activa(mut c) => {
                if let Err(e) = c.tuberia.set_state(gst::State::Paused) {
                    *self = Self::Activa(c);
                    return Err(e.to_string());
                }
                c.acumulado += c.inicio.elapsed();
                c.nivel = 0.;
                Self::Pausada(c)
            }
            Self::Pausada(mut c) => {
                if let Err(e) = c.tuberia.set_state(gst::State::Playing) {
                    *self = Self::Pausada(c);
                    return Err(e.to_string());
                }
                c.inicio = Instant::now();
                Self::Activa(c)
            }
            Self::Inactiva => Self::Inactiva,
        };
        Ok(())
    }
    pub fn tiempo(&self) -> Duration {
        match self {
            Self::Activa(c) => c.acumulado + c.inicio.elapsed(),
            Self::Pausada(c) => c.acumulado,
            Self::Inactiva => Duration::ZERO,
        }
    }
    pub fn nivel(&self) -> f32 {
        match self {
            Self::Activa(c) => c.nivel,
            _ => 0.,
        }
    }
    pub fn comprobar(&mut self) -> Resultado<()> {
        let c = match self {
            Self::Activa(c) | Self::Pausada(c) => c,
            Self::Inactiva => return Ok(()),
        };
        let bus = c.tuberia.bus().expect("la tubería tiene bus");
        while let Some(mensaje) = bus.pop() {
            match mensaje.view() {
                gst::MessageView::Error(e) => {
                    c.fin = Some(Fin::Fallo);
                    return Err(format!("La captura se interrumpió: {}", e.error()));
                }
                gst::MessageView::Eos(_) => {
                    c.fin = Some(Fin::Completa);
                    return Err("El micrófono dejó de enviar audio".into());
                }
                gst::MessageView::Element(e) => {
                    if let Some(s) = e.structure()
                        && s.name() == "level"
                    {
                        // «level» publica GValueArray de GLib, no una lista de GStreamer.
                        if let Ok(niveles) = s.get::<gst::glib::ValueArray>("rms")
                            && let Some(valor) = niveles.iter().next()
                            && let Ok(db) = valor.get::<f64>()
                        {
                            c.nivel = (10_f64.powf(db / 20.) as f32).clamp(0., 1.);
                        }
                    }
                }
                _ => (),
            }
        }
        Ok(())
    }
    pub fn finalizar(&mut self) -> Resultado<Option<PathBuf>> {
        let previo = std::mem::replace(self, Self::Inactiva);
        let mut c = match previo {
            Self::Activa(c) | Self::Pausada(c) => c,
            Self::Inactiva => return Ok(None),
        };
        if matches!(c.fin.take(), Some(Fin::Completa)) {
            c.tuberia
                .set_state(gst::State::Null)
                .map_err(|e| e.to_string())?;
            return Ok(Some(std::mem::take(&mut c.ruta)));
        }
        c.tuberia
            .set_state(gst::State::Playing)
            .map_err(|e| e.to_string())?;
        c.tuberia.send_event(gst::event::Eos::new());
        let mensaje = c
            .tuberia
            .bus()
            .expect("la tubería tiene bus")
            .timed_pop_filtered(
                gst::ClockTime::from_seconds(5),
                &[gst::MessageType::Eos, gst::MessageType::Error],
            );
        let parada = c
            .tuberia
            .set_state(gst::State::Null)
            .map_err(|e| e.to_string());
        parada?;
        match mensaje.as_ref().map(|m| m.view()) {
            Some(gst::MessageView::Eos(_)) => Ok(Some(std::mem::take(&mut c.ruta))),
            Some(gst::MessageView::Error(e)) => Err(format!(
                "No se pudo cerrar el audio; se conserva {}: {}",
                c.ruta.display(),
                e.error()
            )),
            _ => Err(format!(
                "La grabación no terminó de cerrarse; se conserva {}",
                c.ruta.display()
            )),
        }
    }
}
impl Drop for Captura {
    fn drop(&mut self) {
        if let Err(e) = self.tuberia.set_state(gst::State::Null) {
            eprintln!("No se pudo liberar el micrófono: {e}");
        }
    }
}

pub struct Reproductor {
    tuberia: gst::Element,
    pub activo: bool,
    pub velocidad: f64,
    pub repetir: bool,
}
impl Reproductor {
    pub fn nuevo() -> Resultado<Self> {
        gst::init().map_err(|e| e.to_string())?;
        let tuberia = gst::ElementFactory::make("playbin")
            .build()
            .map_err(|e| e.to_string())?;
        tuberia.set_property_from_str("flags", "audio+soft-volume+buffering");
        #[cfg(feature = "pruebas-ui")]
        if std::env::var_os("BOOKOS_GRABADORA_AUDIO_PRUEBA").is_some() {
            tuberia.set_property(
                "audio-sink",
                gst::ElementFactory::make("fakesink")
                    .property("sync", true)
                    .build()
                    .map_err(|e| e.to_string())?,
            );
        }
        Ok(Self {
            tuberia,
            activo: false,
            velocidad: 1.,
            repetir: false,
        })
    }
    pub fn abrir(&mut self, ruta: &Path) -> Resultado<()> {
        self.parar()?;
        let uri = gst::glib::filename_to_uri(ruta, None).map_err(|e| e.to_string())?;
        self.tuberia.set_property("uri", uri.as_str());
        self.tuberia
            .set_state(gst::State::Paused)
            .map_err(|e| e.to_string())?;
        self.tuberia
            .state(gst::ClockTime::from_seconds(2))
            .0
            .map_err(|e| e.to_string())?;
        self.buscar(0)?;
        Ok(())
    }
    pub fn alternar(&mut self) -> Resultado<()> {
        self.tuberia
            .set_state(if self.activo {
                gst::State::Paused
            } else {
                gst::State::Playing
            })
            .map_err(|e| e.to_string())?;
        self.activo = !self.activo;
        Ok(())
    }
    pub fn parar(&mut self) -> Resultado<()> {
        self.tuberia
            .set_state(gst::State::Null)
            .map_err(|e| e.to_string())?;
        self.activo = false;
        Ok(())
    }
    pub fn posicion(&self) -> u64 {
        self.tuberia
            .query_position::<gst::ClockTime>()
            .map_or(0, |t| t.mseconds())
    }
    pub fn duracion(&self) -> u64 {
        self.tuberia
            .query_duration::<gst::ClockTime>()
            .map_or(0, |t| t.mseconds())
    }
    pub fn buscar(&self, ms: u64) -> Resultado<()> {
        self.tuberia
            .seek(
                self.velocidad,
                gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE,
                gst::SeekType::Set,
                gst::ClockTime::from_mseconds(ms),
                gst::SeekType::None,
                gst::ClockTime::NONE,
            )
            .map_err(|e| e.to_string())
    }
    pub fn comprobar(&mut self) -> Resultado<()> {
        if let Some(bus) = self.tuberia.bus() {
            while let Some(m) = bus.pop() {
                match m.view() {
                    gst::MessageView::Error(e) => {
                        self.activo = false;
                        return Err(format!("No se pudo reproducir: {}", e.error()));
                    }
                    gst::MessageView::Eos(_) => {
                        if self.repetir {
                            self.buscar(0)?;
                        } else {
                            self.tuberia
                                .set_state(gst::State::Paused)
                                .map_err(|e| e.to_string())?;
                            self.activo = false;
                            self.buscar(0)?;
                        }
                    }
                    _ => (),
                }
            }
        }
        Ok(())
    }
}
impl Drop for Reproductor {
    fn drop(&mut self) {
        if let Err(e) = self.parar() {
            eprintln!("No se pudo liberar la reproducción: {e}");
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    #[test]
    fn la_captura_nativa_pausa_reanuda_y_escribe_un_opus_reproducible() -> Resultado<()> {
        let carpeta = std::env::temp_dir().join(format!(
            "grabadora-audio-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|e| e.to_string())?
                .as_nanos()
        ));
        std::fs::create_dir_all(&carpeta).map_err(|e| e.to_string())?;
        let mut audio = Grabando::nueva();
        audio.iniciar_con_fuente(
            &carpeta,
            "default",
            "mid",
            "audiotestsrc is-live=true name=microfono",
        )?;
        std::thread::sleep(Duration::from_millis(220));
        audio.comprobar()?;
        assert!(audio.nivel() > 0.);
        audio.alternar()?;
        let pausado = audio.tiempo();
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(audio.tiempo(), pausado);
        audio.alternar()?;
        std::thread::sleep(Duration::from_millis(220));
        let ruta = audio.finalizar()?.ok_or("Falta la grabación finalizada")?;
        let salida = std::process::Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-show_entries",
                "stream=codec_name:format=duration",
                "-of",
                "json",
            ])
            .arg(ruta)
            .output()
            .map_err(|e| e.to_string())?;
        std::fs::remove_dir_all(carpeta).map_err(|e| e.to_string())?;
        assert!(
            salida.status.success(),
            "{}",
            String::from_utf8_lossy(&salida.stderr)
        );
        let datos: serde_json::Value =
            serde_json::from_slice(&salida.stdout).map_err(|e| e.to_string())?;
        assert_eq!(datos["streams"][0]["codec_name"], "opus");
        let duracion = datos["format"]["duration"]
            .as_str()
            .ok_or("Falta la duración")?
            .parse::<f64>()
            .map_err(|e| e.to_string())?;
        assert!(
            (0.3..0.8).contains(&duracion),
            "Duración incorrecta tras pausar: {duracion}"
        );
        assert!(matches!(audio, Grabando::Inactiva));
        Ok(())
    }
}
