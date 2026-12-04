use crate::*;
use gpui::{EntityInputHandler, InputEvent, KeyDownEvent, Keystroke, MouseDownEvent, MouseUpEvent};
use serde_json::{Value, json};
use std::time::Duration;

pub fn iniciar(vista: &Entity<Vista>, w: &Window, cx: &mut App) {
    let Some(ruta) = std::env::var_os("BOOKOS_GRABADORA_CONTROL").map(std::path::PathBuf::from)
    else {
        return;
    };
    let vista = vista.downgrade();
    w.spawn(cx, async move |cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(60))
                .await;
            let Ok(texto) = std::fs::read_to_string(&ruta) else {
                continue;
            };
            if let Err(e) = std::fs::remove_file(&ruta) {
                eprintln!("No se pudo consumir la orden: {e}");
                break;
            }
            let resultado = serde_json::from_str::<Value>(&texto)
                .map_err(|e| e.to_string())
                .and_then(|o| {
                    cx.update(|w, cx| ejecutar(&vista, w, cx, &o))
                        .map_err(|e| e.to_string())?
                });
            let valor = resultado.unwrap_or_else(|e| json!({"error_prueba":e}));
            if let Err(e) = std::fs::write(ruta.with_extension("respuesta"), valor.to_string()) {
                eprintln!("No se pudo escribir la respuesta: {e}");
            }
        }
    })
    .detach();
}
fn ejecutar(
    vista: &gpui::WeakEntity<Vista>,
    w: &mut Window,
    cx: &mut App,
    o: &Value,
) -> Result<Value, String> {
    let accion = o["accion"].as_str().ok_or("Falta la acción de prueba")?;
    match accion {
        "activar" => w.activate_window(),
        "cerrar" => w.remove_window(),
        "tecla" => { let keystroke = Keystroke::parse(o["tecla"].as_str().ok_or("Falta la tecla")?).map_err(|e| e.to_string())?; w.dispatch_event(KeyDownEvent { keystroke, is_held:false, prefer_character_input:false }.to_platform_input(), cx); }
        "clic" => {
            let posicion = gpui::point(px(o["x"].as_f64().ok_or("Falta x")? as f32), px(o["y"].as_f64().ok_or("Falta y")? as f32));
            w.dispatch_event(MouseDownEvent { button:gpui::MouseButton::Left,position:posicion,click_count:1,..Default::default() }.to_platform_input(),cx);
            w.dispatch_event(MouseUpEvent { button:gpui::MouseButton::Left,position:posicion,click_count:1,..Default::default() }.to_platform_input(),cx);
        }
        _ => return vista.update(cx, |v, cx| {
            let a = match accion {
                "estado" => return Ok(json!({"fase":format!("{:?}",v.fase),"transcurrido":v.transcurrido,"posicion":v.posicion,"duracion":v.duracion,"reproduciendo":v.reproduciendo,"grabaciones":v.grabaciones,"seleccion":v.seleccion,"cargando":v.cargando,"ocupado":v.ocupado,"error":v.error,"configurando":v.configurando,"ingles":v.ingles,"ajustes":v.ajustes,"tamano":[f32::from(w.viewport_size().width),f32::from(w.viewport_size().height)]})),
                "grabar" => Accion::Grabar, "pausar" => Accion::Pausar, "terminar" => Accion::Detener,
                "guardar" => { v.nombre.update(cx, |c, cx| c.poner_texto(o["nombre"].as_str().unwrap_or("Prueba de audio").to_owned(), cx)); Accion::GuardarAudio },
                "descartar" => Accion::Descartar,
                "seleccionar" => Accion::Seleccionar(o["ruta"].as_str().ok_or("Falta la ruta")?.to_owned()),
                "reproducir" => Accion::Reproducir,
                "transcribir" => Accion::Transcribir,
                "favorita" => Accion::Favorita,
                "renombrar" => { v.nombre.update(cx, |c, cx| c.poner_texto(o["nombre"].as_str().unwrap_or("Renombrada").to_owned(), cx)); Accion::Renombrar },
                "guardar_detalles" => Accion::GuardarDetalles,
                "configurar" => Accion::Configurar,
                "texto" => {
                    let campo = match o["campo"].as_str() { Some("buscador")=>&v.buscador, Some("notas")=>&v.notas, Some("etiquetas")=>&v.etiquetas, Some("transcripcion")=>&v.transcripcion, Some("modelo")=>&v.modelo, _=>&v.nombre };
                    campo.read(cx).focus_handle(cx).focus(w,cx);
                    campo.update(cx,|c,cx| { c.seleccionar_todo(cx); c.replace_text_in_range(None,o["texto"].as_str().unwrap_or_default(),w,cx); });
                    return Ok(json!({"correcto":true}));
                }
                _ => return Err("Acción de prueba desconocida".into()),
            };
            v.accion(a,w,cx);
            Ok(json!({"correcto":true}))
        }).map_err(|e| e.to_string())?,
    }
    Ok(json!({"correcto":true}))
}
