//! Campo de texto adaptado de la plantilla para notas y contraseñas. GPUI no trae widgets hechos: cada campo es una
//! entidad que habla con el método de campo de la plataforma (`EntityInputHandler`)
//! y pinta sus propias líneas y su cursor.

use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, Element, ElementId, ElementInputHandler,
    Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable, GlobalElementId, Hsla,
    InspectorElementId, IntoElement, KeyBinding, LayoutId, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point, SharedString, Style, TextRun,
    UTF16Selection, Window, WrappedLine, actions, div, fill, point, prelude::*, px, relative, size,
};

actions!(
    campo,
    [
        Borrar,
        Suprimir,
        Izquierda,
        Derecha,
        SelIzquierda,
        SelDerecha,
        SelTodo,
        Inicio,
        Fin,
        Pegar,
        Copiar,
        Cortar,
        Confirmar,
        Arriba,
        Abajo,
        DeshacerTexto,
        RehacerTexto,
    ]
);

pub fn atajos() -> Vec<KeyBinding> {
    let ctx = Some("Campo");
    vec![
        KeyBinding::new("backspace", Borrar, ctx),
        KeyBinding::new("delete", Suprimir, ctx),
        KeyBinding::new("left", Izquierda, ctx),
        KeyBinding::new("right", Derecha, ctx),
        KeyBinding::new("shift-left", SelIzquierda, ctx),
        KeyBinding::new("shift-right", SelDerecha, ctx),
        KeyBinding::new("secondary-a", SelTodo, ctx),
        KeyBinding::new("secondary-v", Pegar, ctx),
        KeyBinding::new("secondary-c", Copiar, ctx),
        KeyBinding::new("secondary-x", Cortar, ctx),
        KeyBinding::new("home", Inicio, ctx),
        KeyBinding::new("end", Fin, ctx),
        KeyBinding::new("enter", Confirmar, ctx),
        KeyBinding::new("up", Arriba, ctx),
        KeyBinding::new("down", Abajo, ctx),
        KeyBinding::new("secondary-z", DeshacerTexto, ctx),
        KeyBinding::new("secondary-shift-z", RehacerTexto, ctx),
    ]
}

pub struct Cambio;
pub struct Confirmado;

pub struct Campo {
    foco: FocusHandle,
    texto: SharedString,
    pista: SharedString,
    seleccion: Range<usize>,
    invertida: bool,
    marcado: Option<Range<usize>>,
    lineas: Vec<(usize, Point<Pixels>, WrappedLine)>,
    pub multilinea: bool,
    pub secreto: bool,
    desplazamiento: Point<Pixels>,
    anteriores: Vec<(SharedString, Range<usize>, bool)>,
    siguientes: Vec<(SharedString, Range<usize>, bool)>,
    caja: Option<Bounds<Pixels>>,
    arrastrando: bool,
    pub color_pista: Hsla,
    pub color_cursor: Hsla,
}

impl EventEmitter<Cambio> for Campo {}
impl EventEmitter<Confirmado> for Campo {}

impl Campo {
    pub fn new(
        inicial: impl Into<SharedString>,
        pista: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> Self {
        let texto: SharedString = inicial.into();
        let fin = texto.len();
        Self {
            foco: cx.focus_handle(),
            texto,
            pista: pista.into(),
            seleccion: fin..fin,
            invertida: false,
            marcado: None,
            lineas: Vec::new(),
            multilinea: false,
            secreto: false,
            desplazamiento: point(px(0.), px(0.)),
            anteriores: Vec::new(),
            siguientes: Vec::new(),
            caja: None,
            arrastrando: false,
            color_pista: gpui::black().opacity(0.45),
            color_cursor: gpui::rgb(0x007aff).into(),
        }
    }

    pub fn poner_pista(&mut self, pista: &'static str) {
        self.pista = pista.into();
    }

    pub fn texto(&self) -> &str {
        &self.texto
    }

    pub fn poner_texto(&mut self, nuevo: impl Into<SharedString>, cx: &mut Context<Self>) {
        let t: SharedString = nuevo.into();
        let fin = t.len();
        self.texto = t;
        self.seleccion = fin..fin;
        self.invertida = false;
        self.marcado = None;
        cx.notify();
    }

    pub fn seleccionar_todo(&mut self, cx: &mut Context<Self>) {
        self.seleccion = 0..self.texto.len();
        self.invertida = false;
        cx.notify();
    }

    pub fn vaciar(&mut self, cx: &mut Context<Self>) {
        if self.texto.is_empty() {
            return;
        }
        self.texto = "".into();
        self.seleccion = 0..0;
        self.invertida = false;
        self.marcado = None;
        cx.emit(Cambio);
        cx.notify();
    }

    fn cursor(&self) -> usize {
        if self.invertida {
            self.seleccion.start
        } else {
            self.seleccion.end
        }
    }

    fn mover(&mut self, destino: usize, cx: &mut Context<Self>) {
        self.seleccion = destino..destino;
        self.invertida = false;
        cx.notify();
    }

    fn extender(&mut self, destino: usize, cx: &mut Context<Self>) {
        if self.invertida {
            self.seleccion.start = destino;
        } else {
            self.seleccion.end = destino;
        }
        if self.seleccion.start > self.seleccion.end {
            self.invertida = !self.invertida;
            self.seleccion = self.seleccion.end..self.seleccion.start;
        }
        cx.notify();
    }

    fn registrar_cambio(&mut self) {
        if self.anteriores.len() == 128 {
            self.anteriores.remove(0);
        }
        self.anteriores
            .push((self.texto.clone(), self.seleccion.clone(), self.invertida));
        self.siguientes.clear();
    }
    fn deshacer_texto(&mut self, _: &DeshacerTexto, _: &mut Window, cx: &mut Context<Self>) {
        if let Some((texto, seleccion, invertida)) = self.anteriores.pop() {
            self.siguientes.push((
                std::mem::replace(&mut self.texto, texto),
                std::mem::replace(&mut self.seleccion, seleccion),
                std::mem::replace(&mut self.invertida, invertida),
            ));
            self.marcado = None;
            cx.emit(Cambio);
            cx.notify();
        }
    }
    fn rehacer_texto(&mut self, _: &RehacerTexto, _: &mut Window, cx: &mut Context<Self>) {
        if let Some((texto, seleccion, invertida)) = self.siguientes.pop() {
            self.anteriores.push((
                std::mem::replace(&mut self.texto, texto),
                std::mem::replace(&mut self.seleccion, seleccion),
                std::mem::replace(&mut self.invertida, invertida),
            ));
            self.marcado = None;
            cx.emit(Cambio);
            cx.notify();
        }
    }
    fn vertical(&mut self, direccion: f32, cx: &mut Context<Self>) {
        if self.multilinea
            && let Some(caja) = self.caja
        {
            let punto = caja.origin
                + self.posicion(self.cursor())
                + point(px(0.), px(20. * direccion + 1.));
            self.mover(self.indice_en(punto), cx);
        }
    }
    fn arriba(&mut self, _: &Arriba, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical(-1., cx);
    }
    fn abajo(&mut self, _: &Abajo, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical(1., cx);
    }

    fn anterior(&self, pos: usize) -> usize {
        self.texto[..pos]
            .char_indices()
            .next_back()
            .map_or(0, |(i, _)| i)
    }

    fn siguiente(&self, pos: usize) -> usize {
        let mut it = self.texto[pos..].char_indices();
        it.next();
        it.next().map_or(self.texto.len(), |(i, _)| pos + i)
    }

    fn izquierda(&mut self, _: &Izquierda, _: &mut Window, cx: &mut Context<Self>) {
        if self.seleccion.is_empty() {
            self.mover(self.anterior(self.cursor()), cx);
        } else {
            self.mover(self.seleccion.start, cx);
        }
    }

    fn derecha(&mut self, _: &Derecha, _: &mut Window, cx: &mut Context<Self>) {
        if self.seleccion.is_empty() {
            self.mover(self.siguiente(self.cursor()), cx);
        } else {
            self.mover(self.seleccion.end, cx);
        }
    }

    fn sel_izquierda(&mut self, _: &SelIzquierda, _: &mut Window, cx: &mut Context<Self>) {
        self.extender(self.anterior(self.cursor()), cx);
    }

    fn sel_derecha(&mut self, _: &SelDerecha, _: &mut Window, cx: &mut Context<Self>) {
        self.extender(self.siguiente(self.cursor()), cx);
    }

    fn sel_todo(&mut self, _: &SelTodo, _: &mut Window, cx: &mut Context<Self>) {
        self.seleccion = 0..self.texto.len();
        self.invertida = false;
        cx.notify();
    }

    fn inicio(&mut self, _: &Inicio, _: &mut Window, cx: &mut Context<Self>) {
        self.mover(0, cx);
    }

    fn fin(&mut self, _: &Fin, _: &mut Window, cx: &mut Context<Self>) {
        self.mover(self.texto.len(), cx);
    }

    fn confirmar(&mut self, _: &Confirmar, _window: &mut Window, cx: &mut Context<Self>) {
        if self.multilinea {
            self.replace_text_in_range(None, "\n", _window, cx);
        } else {
            cx.emit(Confirmado);
        }
    }

    fn borrar(&mut self, _: &Borrar, window: &mut Window, cx: &mut Context<Self>) {
        if self.seleccion.is_empty() {
            self.extender(self.anterior(self.cursor()), cx);
        }
        window.prevent_default();
        self.replace_text_in_range(None, "", window, cx);
    }

    fn suprimir(&mut self, _: &Suprimir, window: &mut Window, cx: &mut Context<Self>) {
        if self.seleccion.is_empty() {
            self.extender(self.siguiente(self.cursor()), cx);
        }
        window.prevent_default();
        self.replace_text_in_range(None, "", window, cx);
    }

    fn pegar(&mut self, _: &Pegar, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(texto) = cx.read_from_clipboard().and_then(|i| i.text()) {
            self.replace_text_in_range(None, &texto, window, cx);
        }
    }

    fn copiar(&mut self, _: &Copiar, _: &mut Window, cx: &mut Context<Self>) {
        if !self.secreto && !self.seleccion.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.texto[self.seleccion.clone()].to_string(),
            ));
        }
    }

    fn cortar(&mut self, _: &Cortar, window: &mut Window, cx: &mut Context<Self>) {
        if !self.secreto && !self.seleccion.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.texto[self.seleccion.clone()].to_string(),
            ));
            self.replace_text_in_range(None, "", window, cx);
        }
    }

    fn al_pulsar(&mut self, e: &MouseDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        self.arrastrando = true;
        let pos = self.indice_en(e.position);
        if e.modifiers.shift {
            self.extender(pos, cx);
        } else {
            self.mover(pos, cx);
        }
    }

    fn al_soltar(&mut self, _: &MouseUpEvent, _window: &mut Window, _: &mut Context<Self>) {
        self.arrastrando = false;
    }

    fn al_mover(&mut self, e: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.arrastrando {
            self.extender(self.indice_en(e.position), cx);
        }
    }

    fn indice_en(&self, p: Point<Pixels>) -> usize {
        if self.texto.is_empty() {
            return 0;
        }
        let Some(caja) = self.caja else { return 0 };
        let punto = p - caja.origin + self.desplazamiento;
        for (inicio, origen, linea) in &self.lineas {
            if punto.y < origen.y + linea.size(px(20.)).height {
                let indice = linea
                    .closest_index_for_position(punto - *origen, px(20.))
                    .unwrap_or_else(|i| i);
                return if self.secreto {
                    self.texto
                        .char_indices()
                        .nth(indice / '•'.len_utf8())
                        .map_or(self.texto.len(), |(i, _)| i)
                } else {
                    (inicio + indice).min(self.texto.len())
                };
            }
        }
        self.texto.len()
    }

    fn posicion(&self, indice: usize) -> Point<Pixels> {
        let indice = if self.secreto {
            self.texto[..indice].chars().count() * '•'.len_utf8()
        } else {
            indice
        };
        self.lineas
            .iter()
            .rev()
            .find_map(|(inicio, origen, linea)| {
                (indice >= *inicio)
                    .then(|| {
                        linea
                            .position_for_index((indice - inicio).min(linea.len()), px(20.))
                            .map(|p| *origen + p)
                    })
                    .flatten()
            })
            .unwrap_or(point(px(0.), px(0.)))
            - self.desplazamiento
    }

    fn a_utf16(&self, byte: usize) -> usize {
        self.texto[..byte].encode_utf16().count()
    }

    fn de_utf16(&self, u16_off: usize) -> usize {
        let mut utf8 = 0;
        let mut u16_contados = 0;
        for c in self.texto.chars() {
            if u16_contados >= u16_off {
                break;
            }
            u16_contados += c.len_utf16();
            utf8 += c.len_utf8();
        }
        utf8
    }

    fn rango_a_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.a_utf16(r.start)..self.a_utf16(r.end)
    }

    fn rango_de_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.de_utf16(r.start)..self.de_utf16(r.end)
    }
}

impl EntityInputHandler for Campo {
    fn text_for_range(
        &mut self,
        rango_utf16: Range<usize>,
        ajustado: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let r = self.rango_de_utf16(&rango_utf16);
        ajustado.replace(self.rango_a_utf16(&r));
        Some(self.texto[r].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignorar_campo: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.rango_a_utf16(&self.seleccion),
            reversed: self.invertida,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marcado.as_ref().map(|r| self.rango_a_utf16(r))
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        self.marcado = None;
    }

    fn replace_text_in_range(
        &mut self,
        rango_utf16: Option<Range<usize>>,
        nuevo: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let r = rango_utf16
            .as_ref()
            .map(|r| self.rango_de_utf16(r))
            .or(self.marcado.clone())
            .unwrap_or(self.seleccion.clone());
        let mut limpio = String::with_capacity(nuevo.len());
        for c in nuevo
            .chars()
            .filter(|&c| c != '\r' && (self.multilinea || c != '\n'))
        {
            limpio.push(c);
        }
        self.registrar_cambio();
        self.texto = (self.texto[..r.start].to_owned() + &limpio + &self.texto[r.end..]).into();
        let pos = r.start + limpio.len();
        self.seleccion = pos..pos;
        self.marcado = None;
        cx.emit(Cambio);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        rango_utf16: Option<Range<usize>>,
        nuevo: &str,
        nueva_sel_utf16: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let r = rango_utf16
            .as_ref()
            .map(|r| self.rango_de_utf16(r))
            .or(self.marcado.clone())
            .unwrap_or(self.seleccion.clone());
        self.texto = (self.texto[..r.start].to_owned() + nuevo + &self.texto[r.end..]).into();
        self.marcado = (!nuevo.is_empty()).then_some(r.start..r.start + nuevo.len());
        self.seleccion = nueva_sel_utf16
            .as_ref()
            .map(|s| self.rango_de_utf16(s))
            .map(|k| k.start + r.start..k.end + r.start)
            .unwrap_or_else(|| r.start + nuevo.len()..r.start + nuevo.len());
        cx.emit(Cambio);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        rango_utf16: Range<usize>,
        caja: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let r = self.rango_de_utf16(&rango_utf16);
        let inicio = self.posicion(r.start);
        Some(Bounds::new(caja.origin + inicio, size(px(2.), px(20.))))
    }

    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.a_utf16(self.indice_en(p)))
    }
}

impl Focusable for Campo {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.foco.clone()
    }
}

impl Render for Campo {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("campo")
            .key_context("Campo")
            .track_focus(&self.foco)
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::borrar))
            .on_action(cx.listener(Self::suprimir))
            .on_action(cx.listener(Self::izquierda))
            .on_action(cx.listener(Self::derecha))
            .on_action(cx.listener(Self::sel_izquierda))
            .on_action(cx.listener(Self::sel_derecha))
            .on_action(cx.listener(Self::sel_todo))
            .on_action(cx.listener(Self::inicio))
            .on_action(cx.listener(Self::fin))
            .on_action(cx.listener(Self::pegar))
            .on_action(cx.listener(Self::copiar))
            .on_action(cx.listener(Self::cortar))
            .on_action(cx.listener(Self::confirmar))
            .on_action(cx.listener(Self::arriba))
            .on_action(cx.listener(Self::abajo))
            .on_action(cx.listener(Self::deshacer_texto))
            .on_action(cx.listener(Self::rehacer_texto))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::al_pulsar))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::al_soltar))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::al_soltar))
            .on_mouse_move(cx.listener(Self::al_mover))
            .w_full()
            .h(px(if self.multilinea { 39. } else { 20. }))
            .overflow_hidden()
            .line_height(px(20.))
            .text_size(px(14.))
            .child(TextoCampo { campo: cx.entity() })
    }
}

struct TextoCampo {
    campo: Entity<Campo>,
}
struct Prepaint {
    lineas: Vec<(usize, Point<Pixels>, WrappedLine)>,
    cursor: Option<PaintQuad>,
    seleccion: Vec<PaintQuad>,
    desplazamiento: Point<Pixels>,
}
impl IntoElement for TextoCampo {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}
impl Element for TextoCampo {
    type RequestLayoutState = ();
    type PrepaintState = Prepaint;
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        w: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut estilo = Style::default();
        estilo.size.width = relative(1.).into();
        estilo.size.height = px(if self.campo.read(cx).multilinea {
            39.
        } else {
            20.
        })
        .into();
        (w.request_layout(estilo, [], cx), ())
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        caja: Bounds<Pixels>,
        _: &mut (),
        w: &mut Window,
        cx: &mut App,
    ) -> Prepaint {
        let e = self.campo.read(cx);
        let estilo = w.text_style();
        let texto: SharedString = if e.texto.is_empty() {
            e.pista.clone()
        } else if e.secreto {
            "•".repeat(e.texto.chars().count()).into()
        } else {
            e.texto.clone()
        };
        let corrida = TextRun {
            len: texto.len(),
            font: estilo.font(),
            color: if e.texto.is_empty() {
                e.color_pista
            } else {
                estilo.color
            },
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let lineas = w
            .text_system()
            .shape_text(
                texto,
                estilo.font_size.to_pixels(w.rem_size()),
                &[corrida],
                e.multilinea.then_some(caja.size.width),
                None,
            )
            .expect("la fuente del campo permite componer su texto");
        let mut y = px(0.);
        let mut inicio = 0;
        let lineas: Vec<_> = lineas
            .into_iter()
            .map(|linea| {
                let origen = point(px(0.), y);
                let offset = inicio;
                y += linea.size(px(20.)).height;
                inicio += linea.len() + 1;
                (offset, origen, linea)
            })
            .collect();
        let cursor_indice = if e.secreto {
            e.texto[..e.cursor()].chars().count() * '•'.len_utf8()
        } else {
            e.cursor()
        };
        let posicion = lineas
            .iter()
            .rev()
            .find_map(|(inicio, origen, linea)| {
                (cursor_indice >= *inicio)
                    .then(|| {
                        linea
                            .position_for_index((cursor_indice - inicio).min(linea.len()), px(20.))
                            .map(|p| *origen + p)
                    })
                    .flatten()
            })
            .unwrap_or(point(px(0.), px(0.)));
        let enfocado = e.foco.is_focused(w);
        let mut desplazamiento = e.desplazamiento;
        if enfocado {
            desplazamiento.y = desplazamiento
                .y
                .min(posicion.y)
                .max(posicion.y + px(20.) - caja.size.height)
                .max(px(0.));
            if !e.multilinea {
                desplazamiento.x = desplazamiento
                    .x
                    .min(posicion.x)
                    .max(posicion.x + px(2.) - caja.size.width)
                    .max(px(0.));
            }
        }
        let cursor = (enfocado && e.seleccion.is_empty()).then(|| {
            fill(
                Bounds::new(
                    caja.origin + posicion - desplazamiento,
                    size(px(1.5), px(20.)),
                ),
                e.color_cursor,
            )
        });
        let mut seleccion = Vec::new();
        let rango = if e.secreto {
            e.texto[..e.seleccion.start].chars().count() * '•'.len_utf8()
                ..e.texto[..e.seleccion.end].chars().count() * '•'.len_utf8()
        } else {
            e.seleccion.clone()
        };
        if !rango.is_empty() {
            for (inicio, origen, linea) in &lineas {
                let a = rango.start.saturating_sub(*inicio).min(linea.len());
                let b = rango.end.saturating_sub(*inicio).min(linea.len());
                if a >= b {
                    continue;
                }
                let p = linea
                    .position_for_index(a, px(20.))
                    .expect("índice de la línea");
                let q = linea
                    .position_for_index(b, px(20.))
                    .expect("índice de la línea");
                let filas = ((q.y - p.y) / px(20.)).round() as usize;
                for fila in 0..=filas {
                    let izquierda = if fila == 0 { p.x } else { px(0.) };
                    let derecha = if fila == filas { q.x } else { caja.size.width };
                    seleccion.push(fill(
                        Bounds::new(
                            caja.origin + *origen + point(izquierda, p.y + px(20. * fila as f32))
                                - desplazamiento,
                            size((derecha - izquierda).max(px(0.)), px(20.)),
                        ),
                        e.color_cursor.opacity(0.22),
                    ));
                }
            }
        }
        Prepaint {
            lineas,
            cursor,
            seleccion,
            desplazamiento,
        }
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        caja: Bounds<Pixels>,
        _: &mut (),
        p: &mut Prepaint,
        w: &mut Window,
        cx: &mut App,
    ) {
        let foco = self.campo.read(cx).foco.clone();
        w.handle_input(
            &foco,
            ElementInputHandler::new(caja, self.campo.clone()),
            cx,
        );
        for seleccion in p.seleccion.drain(..) {
            w.paint_quad(seleccion);
        }
        for (_, origen, linea) in &p.lineas {
            if let Err(e) = linea.paint(
                caja.origin + *origen - p.desplazamiento,
                px(20.),
                gpui::TextAlign::Left,
                Some(caja),
                w,
                cx,
            ) {
                eprintln!("No se pudo pintar el campo: {e}");
            }
        }
        if let Some(cursor) = p.cursor.take() {
            w.paint_quad(cursor);
        }
        self.campo.update(cx, |e, _| {
            e.lineas = std::mem::take(&mut p.lineas);
            e.caja = Some(caja);
            e.desplazamiento = p.desplazamiento;
        });
    }
}
