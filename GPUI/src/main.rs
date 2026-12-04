mod audio;
mod biblioteca;
mod campo;
#[cfg(feature = "pruebas-ui")]
mod pruebas_ui;
mod trabajador;
mod transcripcion;

use biblioteca::{Ajustes, Grabacion, Metadatos};
use bookos_ui::{
    ItemMenu, Menu, Recursos, Tema,
    controles::{self, EstiloBoton},
    icono, menu, ventana,
};
use campo::{Cambio, Campo};
use gpui::{
    AnyElement, App, Context, Entity, Focusable, FontWeight, KeyBinding, SharedString, Window,
    actions, div, prelude::*, px, size,
};
use std::{collections::VecDeque, sync::mpsc::Sender};
use trabajador::{Evento, Fase, Motor, Orden};

actions!(
    grabadora,
    [
        Grabar, Pausar, Detener, Guardar, Cerrar, Configurar, Tabular
    ]
);
#[derive(Clone)]
enum Accion {
    Seleccionar(String),
    Grabar,
    Pausar,
    Detener,
    GuardarAudio,
    Descartar,
    Reproducir,
    Buscar(u64),
    GuardarDetalles,
    Renombrar,
    Favorita,
    PedirBorrado,
    Borrar,
    Configurar,
    Refrescar,
    Carpeta,
    Modelo,
    AplicarModelo,
    Transcribir,
    Todos,
    Favoritas,
    Calidad(String),
    Microfono(String),
    Motor(String),
    Idioma(String),
    Velocidad(f64),
    Autoguardar,
    CuentaAtras,
    Repetir,
    Paleta,
    Plegar,
    Cancelar,
}
#[derive(PartialEq)]
enum Dialogo {
    Guardar,
    Borrar,
}
struct Vista {
    tema: Tema,
    ingles: bool,
    _motor: Motor,
    ordenes: Sender<Orden>,
    grabaciones: Vec<Grabacion>,
    ajustes: Ajustes,
    micros: Vec<(String, String)>,
    motores: Vec<transcripcion::Motor>,
    seleccion: Option<String>,
    recargar_campos: bool,
    fase: Fase,
    transcurrido: u64,
    posicion: u64,
    duracion: u64,
    reproduciendo: bool,
    niveles: VecDeque<f32>,
    buscador: Entity<Campo>,
    nombre: Entity<Campo>,
    etiquetas: Entity<Campo>,
    notas: Entity<Campo>,
    transcripcion: Entity<Campo>,
    modelo: Entity<Campo>,
    foco: gpui::FocusHandle,
    configurando: bool,
    favoritas: bool,
    cargando: bool,
    ocupado: bool,
    error: Option<String>,
    dialogo: Option<Dialogo>,
    menu: Option<Menu<Accion>>,
    _subs: Vec<gpui::Subscription>,
    _recepcion: gpui::Task<()>,
}
fn ingles() -> bool {
    let preferencia = dirs::config_dir()
        .and_then(|p| std::fs::read_to_string(p.join("bookos/settings.json")).ok())
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v["AppLanguage"].as_str().map(str::to_owned));
    match preferencia.as_deref() {
        Some("en") => true,
        Some("es") => false,
        _ => !["LC_ALL", "LC_MESSAGES", "LANG"]
            .into_iter()
            .filter_map(|k| std::env::var(k).ok())
            .find(|s| !s.is_empty())
            .unwrap_or_default()
            .starts_with("es"),
    }
}
fn recursos(ruta: &str) -> Option<&'static [u8]> {
    macro_rules! iconos { ($($n:literal),*) => { match ruta { $(concat!("iconos/",$n,".svg") => Some(include_bytes!(concat!("../assets/iconos/",$n,".svg")).as_slice()),)* _ => None } }; }
    iconos!(
        "microphone",
        "play",
        "pause",
        "stop",
        "trash",
        "cog-6-tooth",
        "arrow-down-tray",
        "magnifying-glass",
        "star",
        "folder-open",
        "document-text",
        "arrow-path",
        "ventana-minimizar",
        "ventana-maximizar",
        "ventana-restaurar",
        "ventana-cerrar"
    )
}
impl Vista {
    fn nueva(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut motor = Motor::nuevo();
        let ordenes = motor.ordenes.clone();
        let mut receptor = motor.eventos.take().expect("el receptor se toma una vez");
        let recepcion = cx.spawn_in(w, async move |vista, cx| {
            loop {
                let (siguiente, evento) = cx
                    .background_executor()
                    .spawn(async move {
                        let evento = receptor.recv();
                        (receptor, evento)
                    })
                    .await;
                receptor = siguiente;
                let Ok(evento) = evento else {
                    break;
                };
                if vista
                    .update_in(cx, |v, w, cx| v.recibir(evento, w, cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        let crear = |pista: &'static str, multilinea: bool, cx: &mut Context<Self>| {
            cx.new(|cx| {
                let mut c = Campo::new("", pista, cx);
                c.multilinea = multilinea;
                c
            })
        };
        let buscador = crear("Buscar…", false, cx);
        let nombre = crear("Nombre", false, cx);
        let etiquetas = crear("Etiquetas separadas por comas", false, cx);
        let notas = crear("Notas sobre esta grabación…", true, cx);
        let transcripcion = crear("La transcripción aparecerá aquí…", true, cx);
        let modelo = crear("Ruta del modelo local", false, cx);
        let mut subs = vec![
            cx.observe_window_activation(w, |v, w, cx| {
                if w.is_window_active() {
                    v.recargar(w, cx);
                }
            }),
            cx.observe_window_appearance(w, |v, w, cx| v.recargar(w, cx)),
        ];
        for campo in [
            &buscador,
            &nombre,
            &etiquetas,
            &notas,
            &transcripcion,
            &modelo,
        ] {
            subs.push(cx.subscribe(campo, |_, _, _: &Cambio, cx| cx.notify()));
        }
        subs.push(
            cx.subscribe_in(&nombre, w, |v, _, _: &campo::Confirmado, w, cx| {
                v.accion(
                    if v.dialogo == Some(Dialogo::Guardar) {
                        Accion::GuardarAudio
                    } else {
                        Accion::Renombrar
                    },
                    w,
                    cx,
                );
            }),
        );
        subs.push(
            cx.subscribe_in(&modelo, w, |v, _, _: &campo::Confirmado, w, cx| {
                v.accion(Accion::AplicarModelo, w, cx)
            }),
        );
        let foco = cx.focus_handle();
        w.focus(&foco, cx);
        let mut vista = Self {
            tema: Tema::para_ventana("auto", w),
            ingles: ingles(),
            _motor: motor,
            ordenes,
            grabaciones: Vec::new(),
            ajustes: Ajustes::default(),
            micros: Vec::new(),
            motores: Vec::new(),
            seleccion: None,
            recargar_campos: false,
            fase: Fase::Inactiva,
            transcurrido: 0,
            posicion: 0,
            duracion: 0,
            reproduciendo: false,
            niveles: VecDeque::new(),
            buscador,
            nombre,
            etiquetas,
            notas,
            transcripcion,
            modelo,
            foco,
            configurando: false,
            favoritas: false,
            cargando: true,
            ocupado: false,
            error: None,
            dialogo: None,
            menu: None,
            _subs: subs,
            _recepcion: recepcion,
        };
        vista.recargar(w, cx);
        vista
    }
    fn t(&self, es: &'static str, en: &'static str) -> &'static str {
        if self.ingles { en } else { es }
    }
    fn enviar(&mut self, orden: Orden) {
        if let Err(e) = self.ordenes.send(orden) {
            self.error = Some(format!("El trabajador de audio no responde: {e}"));
        }
    }
    fn recargar(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.ingles = ingles();
        let oscuro = matches!(
            w.appearance(),
            gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
        );
        self.tema = if self.ajustes.paleta {
            Tema::cargar(oscuro)
        } else if oscuro {
            Tema::oscuro()
        } else {
            Tema::claro()
        };
        w.set_window_title(self.t("Grabadora de voz", "Voice Recorder"));
        for (campo, pista) in [
            (&self.buscador, self.t("Buscar…", "Search…")),
            (&self.nombre, self.t("Nombre", "Name")),
            (
                &self.etiquetas,
                self.t("Etiquetas separadas por comas", "Comma separated tags"),
            ),
            (
                &self.notas,
                self.t("Notas sobre esta grabación…", "Notes about this recording…"),
            ),
            (
                &self.transcripcion,
                self.t(
                    "La transcripción aparecerá aquí…",
                    "The transcript will appear here…",
                ),
            ),
            (
                &self.modelo,
                self.t("Ruta del modelo local", "Local model path"),
            ),
        ] {
            campo.update(cx, |c, _| {
                c.color_cursor = self.tema.blue;
                c.color_pista = self.tema.tx2;
                c.poner_pista(pista);
            });
        }
        cx.notify();
    }
    fn recibir(&mut self, evento: Evento, w: &mut Window, cx: &mut Context<Self>) {
        match evento {
            Evento::Biblioteca(lista, ajustes, micros, motores) => {
                self.motores = motores;
                self.grabaciones = lista;
                self.ajustes = ajustes;
                self.micros = micros;
                self.cargando = false;
                self.modelo
                    .update(cx, |c, cx| c.poner_texto(self.ajustes.modelo.clone(), cx));
                if self.recargar_campos {
                    self.poner_detalles(cx);
                    self.recargar_campos = false;
                }
                self.recargar(w, cx);
            }
            Evento::Estado(e) => {
                if e.fase == Fase::SinGuardar && self.fase != Fase::SinGuardar {
                    self.nombre.update(cx, |c, cx| {
                        c.poner_texto(
                            if self.ingles {
                                "Recording"
                            } else {
                                "Grabación"
                            },
                            cx,
                        )
                    });
                    self.dialogo = Some(Dialogo::Guardar);
                }
                self.fase = e.fase;
                self.transcurrido = e.transcurrido;
                self.reproduciendo = e.reproduciendo;
                self.posicion = e.posicion;
                self.duracion = e.duracion;
                if self.fase == Fase::Grabando {
                    self.niveles.push_back(e.nivel);
                    if self.niveles.len() > 120 {
                        self.niveles.pop_front();
                    }
                }
            }
            Evento::Guardada(ruta) => {
                self.seleccion = Some(ruta.clone());
                self.recargar_campos = true;
                self.enviar(Orden::Abrir(ruta));
                self.dialogo = None;
            }
            Evento::Meta(ruta, meta) => {
                if self.seleccion.as_deref() == Some(&ruta) {
                    self.transcripcion
                        .update(cx, |c, cx| c.poner_texto(meta.transcripcion, cx));
                }
            }
            Evento::Error(e) => {
                self.error = Some(e);
                self.ocupado = false;
            }
            Evento::Ocupado(ocupado) => self.ocupado = ocupado,
        }
        cx.notify();
    }
    fn seleccionada(&self) -> Option<&Grabacion> {
        self.seleccion
            .as_ref()
            .and_then(|ruta| self.grabaciones.iter().find(|g| &g.ruta == ruta))
    }
    fn poner_detalles(&mut self, cx: &mut Context<Self>) {
        if let Some(g) = self.seleccionada().cloned() {
            self.nombre.update(cx, |c, cx| {
                c.poner_texto(g.nombre, cx);
                c.seleccionar_todo(cx);
            });
            self.etiquetas
                .update(cx, |c, cx| c.poner_texto(g.meta.etiquetas.join(", "), cx));
            self.notas
                .update(cx, |c, cx| c.poner_texto(g.meta.notas, cx));
            self.transcripcion
                .update(cx, |c, cx| c.poner_texto(g.meta.transcripcion, cx));
        }
    }
    fn accion(&mut self, accion: Accion, w: &mut Window, cx: &mut Context<Self>) {
        if self.cargando {
            return;
        }
        self.menu = None;
        match accion {
            Accion::Seleccionar(ruta) => {
                self.seleccion = Some(ruta.clone());
                self.poner_detalles(cx);
                self.enviar(Orden::Abrir(ruta));
                self.configurando = false;
            }
            Accion::Grabar => {
                self.error = None;
                self.niveles.clear();
                self.enviar(Orden::Iniciar);
            }
            Accion::Pausar => self.enviar(Orden::Pausar),
            Accion::Detener => self.enviar(Orden::Finalizar),
            Accion::GuardarAudio => {
                let nombre = self.nombre.read(cx).texto().to_owned();
                self.enviar(Orden::Guardar(nombre));
            }
            Accion::Descartar => {
                self.enviar(Orden::Descartar);
                self.dialogo = None;
            }
            Accion::Reproducir => self.enviar(Orden::Reproducir),
            Accion::Buscar(ms) => self.enviar(Orden::Buscar(ms)),
            Accion::GuardarDetalles => {
                if let Some(g) = self.seleccionada() {
                    let meta = Metadatos {
                        favorita: g.meta.favorita,
                        etiquetas: self
                            .etiquetas
                            .read(cx)
                            .texto()
                            .split(',')
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned)
                            .collect(),
                        notas: self.notas.read(cx).texto().to_owned(),
                        transcripcion: self.transcripcion.read(cx).texto().to_owned(),
                    };
                    self.enviar(Orden::Meta(g.ruta.clone(), meta));
                }
            }
            Accion::Renombrar => {
                if let Some(g) = self.seleccionada() {
                    self.enviar(Orden::Renombrar(
                        g.ruta.clone(),
                        self.nombre.read(cx).texto().to_owned(),
                    ));
                }
            }
            Accion::Favorita => {
                if let Some(g) = self.seleccionada() {
                    let mut meta = g.meta.clone();
                    meta.favorita = !meta.favorita;
                    self.enviar(Orden::Meta(g.ruta.clone(), meta));
                }
            }
            Accion::PedirBorrado => self.dialogo = Some(Dialogo::Borrar),
            Accion::Borrar => {
                if let Some(ruta) = self.seleccion.take() {
                    self.enviar(Orden::Borrar(ruta));
                }
                self.dialogo = None;
            }
            Accion::Configurar => self.configurando = !self.configurando,
            Accion::Refrescar => self.enviar(Orden::Refrescar),
            Accion::Carpeta => self.enviar(Orden::MostrarCarpeta),
            Accion::Modelo => self.enviar(Orden::ElegirModelo),
            Accion::AplicarModelo => {
                self.ajustes.modelo = self.modelo.read(cx).texto().trim().to_owned();
                self.guardar_ajustes();
            }
            Accion::Transcribir => {
                if let Some(ruta) = self.seleccion.clone() {
                    self.enviar(Orden::Transcribir(ruta));
                }
            }
            Accion::Todos => self.favoritas = false,
            Accion::Favoritas => self.favoritas = true,
            Accion::Cancelar => {
                self.dialogo = None;
                self.error = None;
                self.buscador.update(cx, |c, cx| c.vaciar(cx));
            }
            Accion::Calidad(c) => {
                self.ajustes.calidad = c;
                self.guardar_ajustes();
            }
            Accion::Microfono(m) => {
                self.ajustes.microfono = m;
                self.guardar_ajustes();
            }
            Accion::Motor(m) => {
                self.ajustes.motor = m;
                self.guardar_ajustes();
            }
            Accion::Idioma(i) => {
                self.ajustes.idioma_transcripcion = i;
                self.guardar_ajustes();
            }
            Accion::Velocidad(v) => {
                self.ajustes.velocidad = v;
                self.guardar_ajustes();
            }
            Accion::Autoguardar => {
                self.ajustes.autoguardar = !self.ajustes.autoguardar;
                self.guardar_ajustes();
            }
            Accion::CuentaAtras => {
                self.ajustes.cuenta_atras = !self.ajustes.cuenta_atras;
                self.guardar_ajustes();
            }
            Accion::Repetir => {
                self.ajustes.repetir = !self.ajustes.repetir;
                self.guardar_ajustes();
            }
            Accion::Paleta => {
                self.ajustes.paleta = !self.ajustes.paleta;
                self.guardar_ajustes();
                self.recargar(w, cx);
            }
            Accion::Plegar => {
                self.ajustes.lateral_plegado = !self.ajustes.lateral_plegado;
                self.guardar_ajustes();
            }
        }
        cx.notify();
    }
    fn guardar_ajustes(&mut self) {
        self.enviar(Orden::Ajustes(self.ajustes.clone()));
    }
    fn campo(&self, campo: &Entity<Campo>, alto: f32) -> AnyElement {
        div()
            .rounded(px(10.))
            .border_1()
            .border_color(self.tema.brd)
            .bg(self.tema.sbg)
            .p(px(10.))
            .h(px(alto))
            .child(campo.clone())
            .into_any_element()
    }
    fn boton(
        &self,
        id: impl Into<gpui::ElementId>,
        texto: impl Into<SharedString>,
        accion: Accion,
        principal: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        controles::boton(
            &self.tema,
            id,
            texto,
            if principal {
                EstiloBoton::Primario
            } else {
                EstiloBoton::Secundario
            },
        )
        .when(principal, |d| d.text_color(self.tema.on_accent))
        .on_click(cx.listener(move |v, _, w, cx| v.accion(accion.clone(), w, cx)))
        .into_any_element()
    }
    fn tarjeta(&self) -> gpui::Div {
        div()
            .p(px(22.))
            .rounded(px(20.))
            .bg(self.tema.card)
            .border_1()
            .border_color(self.tema.brd)
            .flex()
            .flex_col()
            .gap(px(14.))
    }
    fn menu_opciones(&mut self, items: Vec<ItemMenu<Accion>>, w: &Window, cx: &mut Context<Self>) {
        menu::abrir(
            |v: &mut Self| &mut v.menu,
            self,
            w.mouse_position(),
            false,
            items,
            cx,
        );
    }
    fn fila_ajuste(
        &self,
        id: &'static str,
        titulo: &'static str,
        activo: bool,
        accion: Accion,
        cx: &Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        controles::fila(
            &self.tema,
            id,
            titulo,
            None,
            Some(
                controles::interruptor(
                    &self.tema,
                    format!("{id}-interruptor"),
                    activo,
                    cx.listener(move |v, _, w, cx| v.accion(accion.clone(), w, cx)),
                )
                .into_any_element(),
            ),
        )
    }
    fn configuracion(&self, cx: &Context<Self>) -> AnyElement {
        let calidad = self.ajustes.calidad.clone();
        let micro = self
            .micros
            .iter()
            .find(|(id, _)| id == &self.ajustes.microfono)
            .map_or_else(
                || self.t("Predeterminado", "Default").to_owned(),
                |(_, n)| n.clone(),
            );
        let mut contenido = div()
            .id("ajustes-scroll")
            .overflow_y_scroll()
            .p(px(28.))
            .flex()
            .flex_col()
            .gap(px(20.))
            .child(
                div()
                    .text_size(px(28.))
                    .font_weight(FontWeight::BOLD)
                    .child(self.t("Ajustes", "Settings")),
            )
            .child(controles::tarjeta(
                &self.tema,
                vec![
                    controles::fila(
                        &self.tema,
                        "microfono",
                        self.t("Micrófono", "Microphone"),
                        None,
                        Some(
                            controles::selector(&self.tema, "elegir-microfono", micro)
                                .on_click(cx.listener(|v, _, w, cx| {
                                    let items = v
                                        .micros
                                        .iter()
                                        .map(|(id, nombre)| {
                                            ItemMenu::boton(
                                                nombre.clone(),
                                                Accion::Microfono(id.clone()),
                                            )
                                        })
                                        .collect();
                                    v.menu_opciones(items, w, cx);
                                }))
                                .into_any_element(),
                        ),
                    ),
                    controles::fila(
                        &self.tema,
                        "calidad",
                        self.t("Calidad de grabación", "Recording quality"),
                        None,
                        Some(
                            controles::selector(&self.tema, "elegir-calidad", calidad)
                                .on_click(cx.listener(|v, _, w, cx| {
                                    let items = [
                                        ("low", v.t("Ligera · 64 kb/s", "Compact · 64 kb/s")),
                                        ("mid", v.t("Normal · 96 kb/s", "Normal · 96 kb/s")),
                                        ("high", v.t("Alta · 128 kb/s", "High · 128 kb/s")),
                                    ]
                                    .into_iter()
                                    .map(|(id, texto)| {
                                        ItemMenu::boton(texto, Accion::Calidad(id.into()))
                                    })
                                    .collect();
                                    v.menu_opciones(items, w, cx);
                                }))
                                .into_any_element(),
                        ),
                    ),
                    self.fila_ajuste(
                        "autoguardar",
                        self.t(
                            "Guardar automáticamente al terminar",
                            "Save automatically when finished",
                        ),
                        self.ajustes.autoguardar,
                        Accion::Autoguardar,
                        cx,
                    ),
                    self.fila_ajuste(
                        "cuenta",
                        self.t("Cuenta atrás de tres segundos", "Three second countdown"),
                        self.ajustes.cuenta_atras,
                        Accion::CuentaAtras,
                        cx,
                    ),
                    self.fila_ajuste(
                        "paleta",
                        self.t("Paleta del escritorio", "Desktop palette"),
                        self.ajustes.paleta,
                        Accion::Paleta,
                        cx,
                    ),
                ],
            ));
        let disponibles: Vec<_> = self.motores.iter().filter(|m| m.disponible).collect();
        let motor = disponibles
            .iter()
            .find(|m| m.id == self.ajustes.motor)
            .map_or_else(
                || self.t("Seleccionar motor", "Select engine").to_owned(),
                |m| m.nombre.clone(),
            );
        contenido = contenido.child(self.tarjeta().child(div().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).child(self.t("Transcripción local", "Local transcription")))
            .child(controles::selector(&self.tema, "motor", motor).on_click(cx.listener(move |v, _, w, cx| { let items = v.motores.iter().filter(|m| m.disponible).map(|m| ItemMenu::boton(m.nombre.clone(), Accion::Motor(m.id.clone()))).collect(); v.menu_opciones(items, w, cx); })))
            .when(disponibles.is_empty(), |d| d.child(div().text_color(self.tema.tx2).child(self.t("No se ha detectado Whisper.cpp ni Vosk. Configura un motor y su modelo local para transcribir.", "Whisper.cpp and Vosk were not detected. Configure a local engine and model to transcribe."))))
            .child(self.campo(&self.modelo, 42.))
            .child(div().flex().gap(px(8.)).child(self.boton("elegir-modelo", self.t("Elegir modelo…", "Choose model…"), Accion::Modelo, false, cx)).child(self.boton("guardar-modelo", self.t("Aplicar ruta", "Apply path"), Accion::AplicarModelo, false, cx)))
            .child(controles::selector(&self.tema, "idioma-transcripcion", self.ajustes.idioma_transcripcion.clone()).on_click(cx.listener(|v, _, w, cx| { let items = [("auto", v.t("Automático", "Automatic")), ("es", "Español"), ("en", "English")].into_iter().map(|(id, texto)| ItemMenu::boton(texto, Accion::Idioma(id.into()))).collect(); v.menu_opciones(items, w, cx); }))));
        contenido.into_any_element()
    }
    fn contenido(&self, cx: &Context<Self>) -> AnyElement {
        if self.configurando {
            return self.configuracion(cx);
        }
        let grabando = matches!(
            self.fase,
            Fase::Grabando | Fase::Pausada | Fase::CuentaAtras(_)
        );
        let estado = match self.fase {
            Fase::Grabando => self.t("Grabando", "Recording").to_owned(),
            Fase::Pausada => self.t("En pausa", "Paused").to_owned(),
            Fase::CuentaAtras(n) => n.to_string(),
            Fase::SinGuardar => self
                .t("Grabación terminada", "Recording finished")
                .to_owned(),
            Fase::Inactiva => self.t("Listo para grabar", "Ready to record").to_owned(),
        };
        let ondas = div()
            .h(px(64.))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(3.))
            .children(self.niveles.iter().enumerate().map(|(i, n)| {
                div()
                    .id(i)
                    .w(px(3.))
                    .h(px((n.sqrt() * 62.).max(3.)))
                    .rounded_full()
                    .bg(self.tema.blue)
            }));
        let mut captura = self
            .tarjeta()
            .items_center()
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .items_center()
                    .child(icono(
                        "microphone",
                        20.,
                        if grabando {
                            self.tema.red
                        } else {
                            self.tema.blue
                        },
                    ))
                    .child(div().text_color(self.tema.tx2).child(estado)),
            )
            .child(
                div()
                    .text_size(px(52.))
                    .font_family(bookos_ui::FUENTE_MONO)
                    .child(tiempo(self.transcurrido)),
            )
            .child(ondas);
        let controles = if grabando {
            div()
                .flex()
                .gap(px(12.))
                .child(self.boton(
                    "pausar",
                    if self.fase == Fase::Pausada {
                        self.t("Reanudar", "Resume")
                    } else {
                        self.t("Pausar", "Pause")
                    },
                    Accion::Pausar,
                    false,
                    cx,
                ))
                .child(self.boton(
                    "detener",
                    self.t("Terminar", "Finish"),
                    Accion::Detener,
                    true,
                    cx,
                ))
                .child(self.boton(
                    "descartar",
                    self.t("Descartar", "Discard"),
                    Accion::Descartar,
                    false,
                    cx,
                ))
        } else {
            div().child(self.boton(
                "grabar",
                self.t("Grabar · Ctrl+R", "Record · Ctrl+R"),
                Accion::Grabar,
                true,
                cx,
            ))
        };
        captura = captura.child(controles);
        let mut contenido = div()
            .id("contenido-scroll")
            .overflow_y_scroll()
            .p(px(26.))
            .flex()
            .flex_col()
            .gap(px(20.))
            .child(captura);
        if let Some(g) = self.seleccionada() {
            let reproduccion = self
                .tarjeta()
                .child(
                    div()
                        .flex()
                        .gap(px(12.))
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(self.campo(&self.nombre, 42.)),
                        )
                        .child(self.boton(
                            "renombrar",
                            self.t("Renombrar", "Rename"),
                            Accion::Renombrar,
                            false,
                            cx,
                        )),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(10.))
                        .items_center()
                        .child(self.boton(
                            "reproducir",
                            if self.reproduciendo {
                                self.t("Pausar", "Pause")
                            } else {
                                self.t("Reproducir", "Play")
                            },
                            Accion::Reproducir,
                            true,
                            cx,
                        ))
                        .child(div().font_family(bookos_ui::FUENTE_MONO).child(format!(
                            "{} / {}",
                            tiempo(self.posicion),
                            tiempo(self.duracion)
                        )))
                        .child(self.boton(
                            "retroceder",
                            "−10 s",
                            Accion::Buscar(self.posicion.saturating_sub(10000)),
                            false,
                            cx,
                        ))
                        .child(self.boton(
                            "avanzar",
                            "+10 s",
                            Accion::Buscar((self.posicion + 10000).min(self.duracion)),
                            false,
                            cx,
                        )),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .flex_wrap()
                        .children([0.75, 1., 1.25, 1.5, 2.].into_iter().enumerate().map(
                            |(i, v)| {
                                self.boton(
                                    format!("velocidad-{i}"),
                                    format!("{v}×"),
                                    Accion::Velocidad(v),
                                    self.ajustes.velocidad == v,
                                    cx,
                                )
                            },
                        ))
                        .child(self.boton(
                            "repetir",
                            self.t("Repetir", "Loop"),
                            Accion::Repetir,
                            self.ajustes.repetir,
                            cx,
                        )),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(self.boton(
                            "favorita",
                            if g.meta.favorita {
                                self.t("Quitar de favoritas", "Unfavorite")
                            } else {
                                self.t("Marcar favorita", "Favorite")
                            },
                            Accion::Favorita,
                            false,
                            cx,
                        ))
                        .child(self.boton(
                            "borrar",
                            self.t("Borrar…", "Delete…"),
                            Accion::PedirBorrado,
                            false,
                            cx,
                        )),
                );
            let detalles = self
                .tarjeta()
                .child(
                    div()
                        .text_size(px(18.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(self.t("Etiquetas y notas", "Tags and notes")),
                )
                .child(self.campo(&self.etiquetas, 42.))
                .child(self.campo(&self.notas, 100.))
                .child(self.boton(
                    "guardar-detalles",
                    self.t("Guardar cambios · Ctrl+S", "Save changes · Ctrl+S"),
                    Accion::GuardarDetalles,
                    false,
                    cx,
                ));
            let transcripcion = self
                .tarjeta()
                .child(
                    div()
                        .flex()
                        .gap(px(12.))
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(18.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(self.t("Transcripción", "Transcript")),
                        )
                        .child(self.boton(
                            "transcribir",
                            self.t("Transcribir", "Transcribe"),
                            Accion::Transcribir,
                            false,
                            cx,
                        )),
                )
                .child(self.campo(&self.transcripcion, 150.));
            contenido = contenido
                .child(reproduccion)
                .child(detalles)
                .child(transcripcion);
        } else {
            contenido = contenido.child(div().p(px(24.)).text_color(self.tema.tx2).child(self.t(
                "Selecciona una grabación para escucharla, añadir notas o transcribirla.",
                "Select a recording to listen, add notes or transcribe it.",
            )));
        }
        contenido.into_any_element()
    }
    fn lateral(&self, cx: &Context<Self>) -> AnyElement {
        let filtro = self.buscador.read(cx).texto().trim().to_lowercase();
        let lista = self.grabaciones.iter().filter(|g| {
            (!self.favoritas || g.meta.favorita)
                && format!("{} {}", g.nombre, g.meta.etiquetas.join(" "))
                    .to_lowercase()
                    .contains(filtro.trim_start_matches('#'))
        });
        div()
            .w(px(290.))
            .flex_none()
            .bg(self.tema.pane)
            .border_r_1()
            .border_color(self.tema.div)
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(20.))
                            .font_weight(FontWeight::BOLD)
                            .child(self.t("Grabaciones", "Recordings")),
                    )
                    .child(self.boton("plegar", "‹", Accion::Plegar, false, cx)),
            )
            .child(self.campo(&self.buscador, 42.))
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .child(self.boton(
                        "todas",
                        self.t("Todas", "All"),
                        Accion::Todos,
                        !self.favoritas,
                        cx,
                    ))
                    .child(self.boton(
                        "favoritas",
                        self.t("Favoritas", "Favorites"),
                        Accion::Favoritas,
                        self.favoritas,
                        cx,
                    )),
            )
            .child(
                div()
                    .id("lista-grabaciones")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .children(lista.map(|g| {
                        let ruta = g.ruta.clone();
                        div()
                            .id(SharedString::from(ruta.clone()))
                            .rounded(px(12.))
                            .p(px(12.))
                            .cursor_pointer()
                            .bg(if self.seleccion.as_deref() == Some(&ruta) {
                                self.tema.act
                            } else {
                                self.tema.pane
                            })
                            .hover(|s| s.bg(self.tema.hov))
                            .flex()
                            .flex_col()
                            .gap(px(5.))
                            .child(
                                div()
                                    .font_weight(FontWeight::MEDIUM)
                                    .truncate()
                                    .child(format!(
                                        "{}{}",
                                        if g.meta.favorita { "★ " } else { "" },
                                        g.nombre
                                    )),
                            )
                            .child(div().text_size(px(11.)).text_color(self.tema.tx2).child(
                                format!(
                                    "{:.1} MB · {}",
                                    g.tamano as f64 / 1_000_000.,
                                    fecha(g.modificada)
                                ),
                            ))
                            .when(!g.meta.etiquetas.is_empty(), |d| {
                                d.child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(self.tema.blue)
                                        .truncate()
                                        .child(format!("#{}", g.meta.etiquetas.join(" #"))),
                                )
                            })
                            .on_click(cx.listener(move |v, _, w, cx| {
                                v.accion(Accion::Seleccionar(ruta.clone()), w, cx)
                            }))
                    })),
            )
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(self.boton(
                        "carpeta",
                        self.t("Abrir carpeta", "Open folder"),
                        Accion::Carpeta,
                        false,
                        cx,
                    ))
                    .child(self.boton("refrescar", "↻", Accion::Refrescar, false, cx)),
            )
            .into_any_element()
    }
    fn dialogo(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let dialogo = self.dialogo.as_ref()?;
        let guardar = *dialogo == Dialogo::Guardar;
        Some(
            div()
                .absolute()
                .inset_0()
                .bg(self.tema.scrim)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    self.tarjeta()
                        .w(px(420.))
                        .child(
                            div()
                                .text_size(px(22.))
                                .font_weight(FontWeight::BOLD)
                                .child(if guardar {
                                    self.t("Guardar grabación", "Save recording")
                                } else {
                                    self.t("Borrar grabación", "Delete recording")
                                }),
                        )
                        .child(if guardar {
                            self.campo(&self.nombre, 42.)
                        } else {
                            div()
                                .text_color(self.tema.tx2)
                                .child(self.t(
                                    "El archivo se borrará permanentemente.",
                                    "The file will be permanently deleted.",
                                ))
                                .into_any_element()
                        })
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap(px(10.))
                                .child(self.boton(
                                    "cancelar-dialogo",
                                    if guardar {
                                        self.t("Descartar", "Discard")
                                    } else {
                                        self.t("Cancelar", "Cancel")
                                    },
                                    if guardar {
                                        Accion::Descartar
                                    } else {
                                        Accion::Cancelar
                                    },
                                    false,
                                    cx,
                                ))
                                .child(self.boton(
                                    "confirmar-dialogo",
                                    if guardar {
                                        self.t("Guardar", "Save")
                                    } else {
                                        self.t("Borrar", "Delete")
                                    },
                                    if guardar {
                                        Accion::GuardarAudio
                                    } else {
                                        Accion::Borrar
                                    },
                                    true,
                                    cx,
                                )),
                        ),
                )
                .into_any_element(),
        )
    }
}
fn tiempo(ms: u64) -> String {
    format!(
        "{:02}:{:02}.{:02}",
        ms / 60_000,
        ms / 1000 % 60,
        ms / 10 % 100
    )
}
fn fecha(segundos: u64) -> String {
    gst::glib::DateTime::from_unix_local(segundos as i64)
        .and_then(|d| d.format("%d/%m/%Y"))
        .map(|s| s.to_string())
        .unwrap_or_default()
}
impl Render for Vista {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut cuerpo = div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(self.tema.bg)
            .text_color(self.tema.tx)
            .track_focus(&self.foco)
            .key_context("Grabadora")
            .on_action(cx.listener(|v, _: &Grabar, w, cx| v.accion(Accion::Grabar, w, cx)))
            .on_action(cx.listener(|v, _: &Pausar, w, cx| v.accion(Accion::Pausar, w, cx)))
            .on_action(cx.listener(|v, _: &Detener, w, cx| v.accion(Accion::Detener, w, cx)))
            .on_action(
                cx.listener(|v, _: &Guardar, w, cx| v.accion(Accion::GuardarDetalles, w, cx)),
            )
            .on_action(cx.listener(|_, _: &Cerrar, w, _| w.remove_window()))
            .on_action(cx.listener(|v, _: &Configurar, w, cx| v.accion(Accion::Configurar, w, cx)))
            .on_action(cx.listener(|v, _: &Tabular, w, cx| {
                let campos = [
                    &v.buscador,
                    &v.nombre,
                    &v.etiquetas,
                    &v.notas,
                    &v.transcripcion,
                    &v.modelo,
                ];
                let i = campos
                    .iter()
                    .position(|c| c.read(cx).focus_handle(cx).is_focused(w))
                    .map_or(0, |i| (i + 1) % campos.len());
                campos[i].read(cx).focus_handle(cx).focus(w, cx);
            }));
        cuerpo = cuerpo.child(
            div()
                .flex_none()
                .px(px(20.))
                .py(px(12.))
                .flex()
                .items_center()
                .gap(px(10.))
                .child(
                    div()
                        .flex_1()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(self.t("Grabadora de voz", "Voice Recorder")),
                )
                .when(self.ajustes.lateral_plegado, |d| {
                    d.child(self.boton("desplegar", "›", Accion::Plegar, false, cx))
                })
                .child(self.boton(
                    "ajustes",
                    self.t("Ajustes", "Settings"),
                    Accion::Configurar,
                    false,
                    cx,
                )),
        );
        if let Some(error) = &self.error {
            cuerpo = cuerpo.child(
                div()
                    .mx(px(20.))
                    .mb(px(8.))
                    .p(px(12.))
                    .rounded(px(12.))
                    .bg(self.tema.red.opacity(0.12))
                    .flex()
                    .gap(px(10.))
                    .items_center()
                    .child(div().flex_1().text_size(px(13.)).child(error.clone()))
                    .child(self.boton("cerrar-error", "×", Accion::Cancelar, false, cx)),
            );
        }
        if self.ocupado {
            cuerpo = cuerpo.child(div().px(px(24.)).text_color(self.tema.tx2).child(self.t(
                "Transcribiendo con el motor local…",
                "Transcribing with the local engine…",
            )));
        }
        cuerpo = cuerpo.child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .when(!self.ajustes.lateral_plegado, |d| d.child(self.lateral(cx)))
                .child(div().flex_1().min_w_0().child(self.contenido(cx))),
        );
        if let Some(dialogo) = self.dialogo(cx) {
            cuerpo = cuerpo.child(dialogo);
        }
        if let Some(menu) = &self.menu {
            cuerpo = cuerpo.child(menu::pintar(
                menu,
                &self.tema,
                w,
                cx,
                |v| &mut v.menu,
                Self::accion,
            ));
        }
        ventana::marco(
            &self.tema,
            w,
            Some(self.t("Grabadora de voz", "Voice Recorder").into()),
            None,
            cuerpo,
            std::iter::empty(),
        )
    }
}
fn main() {
    gpui_platform::application()
        .with_assets(Recursos(recursos))
        .run(|cx: &mut App| {
            cx.bind_keys(campo::atajos());
            cx.bind_keys([
                KeyBinding::new("secondary-r", Grabar, None),
                KeyBinding::new("secondary-p", Pausar, None),
                KeyBinding::new("secondary-enter", Detener, None),
                KeyBinding::new("secondary-s", Guardar, None),
                KeyBinding::new("secondary-q", Cerrar, None),
                KeyBinding::new("secondary-,", Configurar, None),
                KeyBinding::new("tab", Tabular, Some("Grabadora")),
            ]);
            let opciones = ventana::opciones(
                "bookos-voicerecorder",
                size(px(1120.), px(780.)),
                size(px(800.), px(600.)),
                cx,
            );
            cx.open_window(opciones, |w, cx| {
                let vista = cx.new(|cx| Vista::nueva(w, cx));
                #[cfg(feature = "pruebas-ui")]
                pruebas_ui::iniciar(&vista, w, cx);
                vista
            })
            .expect("el compositor acepta la ventana de la grabadora");
            cx.on_window_closed(|cx, _| cx.quit()).detach();
            cx.activate(true);
        });
}
