use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Metadatos {
    #[serde(rename = "favorite")]
    pub favorita: bool,
    #[serde(rename = "tags")]
    pub etiquetas: Vec<String>,
    #[serde(rename = "transcript")]
    pub transcripcion: String,
    #[serde(rename = "notes")]
    pub notas: String,
}
#[derive(Clone, Serialize)]
pub struct Grabacion {
    pub nombre: String,
    pub ruta: String,
    pub tamano: u64,
    pub modificada: u64,
    pub meta: Metadatos,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Ajustes {
    #[serde(rename = "quality")]
    pub calidad: String,
    #[serde(rename = "autosave")]
    pub autoguardar: bool,
    #[serde(rename = "countdown")]
    pub cuenta_atras: bool,
    #[serde(rename = "micDeviceId")]
    pub microfono: String,
    #[serde(rename = "loop")]
    pub repetir: bool,
    #[serde(rename = "speed")]
    pub velocidad: f64,
    #[serde(rename = "transEngine")]
    pub motor: String,
    #[serde(rename = "transModel")]
    pub modelo: String,
    #[serde(rename = "transLang")]
    pub idioma_transcripcion: String,
    #[serde(rename = "sidebarCollapsed")]
    pub lateral_plegado: bool,
    #[serde(rename = "bookos.dynamicPalette")]
    pub paleta: bool,
    #[serde(flatten)]
    otros: HashMap<String, serde_json::Value>,
}
impl Default for Ajustes {
    fn default() -> Self {
        Self {
            calidad: "mid".into(),
            autoguardar: false,
            cuenta_atras: false,
            microfono: "default".into(),
            repetir: false,
            velocidad: 1.,
            motor: String::new(),
            modelo: String::new(),
            idioma_transcripcion: "auto".into(),
            lateral_plegado: false,
            paleta: true,
            otros: HashMap::new(),
        }
    }
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Estado {
    settings: Ajustes,
    #[serde(flatten)]
    otros: HashMap<String, serde_json::Value>,
}
pub struct Biblioteca {
    pub carpeta: PathBuf,
    config: PathBuf,
    metadatos: HashMap<String, Metadatos>,
    estado: Estado,
}
fn leer<T: serde::de::DeserializeOwned + Default>(ruta: &Path) -> Result<T, String> {
    match fs::read(ruta) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|e| format!("No se pudieron leer los datos de {}: {e}", ruta.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(e.to_string()),
    }
}
pub fn escribir(ruta: &Path, valor: &impl Serialize) -> Result<(), String> {
    let temporal = ruta.with_extension(format!("tmp-{}", std::process::id()));
    let mut archivo = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&temporal)
        .map_err(|e| e.to_string())?;
    serde_json::to_writer_pretty(&mut archivo, valor).map_err(|e| e.to_string())?;
    archivo
        .flush()
        .and_then(|()| archivo.sync_all())
        .map_err(|e| e.to_string())?;
    fs::rename(temporal, ruta).map_err(|e| e.to_string())
}
impl Biblioteca {
    pub fn nueva() -> Result<Self, String> {
        let config = dirs::config_dir()
            .ok_or("No se encuentra la carpeta de configuración")?
            .join("bookos-voicerecorder");
        let carpeta = dirs::audio_dir()
            .or_else(dirs::home_dir)
            .ok_or("No se encuentra la carpeta de grabaciones")?
            .join("BookOS Recordings");
        Self::abrir(config, carpeta)
    }
    fn abrir(config: PathBuf, carpeta: PathBuf) -> Result<Self, String> {
        fs::create_dir_all(&config)
            .and_then(|()| fs::create_dir_all(&carpeta))
            .map_err(|e| e.to_string())?;
        let metadatos = leer(&config.join("metadata.json"))?;
        let estado = leer(&config.join("state.json"))?;
        Ok(Self {
            carpeta,
            config,
            metadatos,
            estado,
        })
    }
    pub fn ajustes(&self) -> Ajustes {
        self.estado.settings.clone()
    }
    pub fn guardar_ajustes(&mut self, ajustes: Ajustes) -> Result<(), String> {
        self.estado.settings = ajustes;
        escribir(&self.config.join("state.json"), &self.estado)
    }
    pub fn listar(&self) -> Result<Vec<Grabacion>, String> {
        let mut lista = Vec::new();
        for entrada in fs::read_dir(&self.carpeta).map_err(|e| e.to_string())? {
            let entrada = entrada.map_err(|e| e.to_string())?;
            let ruta = entrada.path();
            let archivo = entrada.file_name();
            let archivo = archivo.to_string_lossy();
            let interrumpida = archivo
                .strip_prefix(".grabando-")
                .and_then(|s| s.split_once('-'))
                .and_then(|(pid, _)| pid.parse::<u32>().ok())
                .is_some_and(|pid| !Path::new(&format!("/proc/{pid}")).exists());
            if !ruta.is_file() || archivo.starts_with('.') && !interrumpida {
                continue;
            }
            let extension = ruta
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            if !matches!(
                extension.as_str(),
                "webm" | "ogg" | "wav" | "mp3" | "m4a" | "opus"
            ) {
                continue;
            }
            let datos = entrada.metadata().map_err(|e| e.to_string())?;
            let clave = ruta.to_string_lossy().into_owned();
            lista.push(Grabacion {
                nombre: if interrumpida {
                    "Grabación interrumpida".into()
                } else {
                    ruta.file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned()
                },
                ruta: clave.clone(),
                tamano: datos.len(),
                modificada: datos
                    .modified()
                    .map_err(|e| e.to_string())?
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs(),
                meta: self.metadatos.get(&clave).cloned().unwrap_or_default(),
            });
        }
        lista.sort_by_key(|g| std::cmp::Reverse(g.modificada));
        Ok(lista)
    }
    pub fn comprobar_ruta(&self, ruta: &str) -> Result<PathBuf, String> {
        let ruta = fs::canonicalize(ruta).map_err(|e| e.to_string())?;
        let base = fs::canonicalize(&self.carpeta).map_err(|e| e.to_string())?;
        if !ruta.starts_with(base) {
            return Err("Ruta fuera de la carpeta de grabaciones".into());
        }
        Ok(ruta)
    }
    pub fn guardar_meta(&mut self, ruta: &str, meta: Metadatos) -> Result<(), String> {
        self.comprobar_ruta(ruta)?;
        self.metadatos.insert(ruta.to_owned(), meta);
        escribir(&self.config.join("metadata.json"), &self.metadatos)
    }
    pub fn borrar(&mut self, ruta: &str) -> Result<(), String> {
        let canonica = self.comprobar_ruta(ruta)?;
        fs::remove_file(&canonica).map_err(|e| e.to_string())?;
        self.metadatos.remove(ruta);
        self.metadatos
            .remove(&canonica.to_string_lossy().into_owned());
        escribir(&self.config.join("metadata.json"), &self.metadatos)
    }
    pub fn renombrar(&mut self, ruta: &str, nombre: &str) -> Result<String, String> {
        let origen = self.comprobar_ruta(ruta)?;
        let extension = origen
            .extension()
            .and_then(|e| e.to_str())
            .ok_or("Grabación sin extensión")?;
        let seguro = nombre_seguro(nombre);
        if origen.file_stem().and_then(|s| s.to_str()) == Some(seguro.as_str()) {
            return Ok(ruta.to_owned());
        }
        let destino = self.publicar_archivo(&origen, &seguro, extension)?;
        if let Some(meta) = self.metadatos.remove(ruta) {
            self.metadatos.insert(destino.clone(), meta);
        }
        escribir(&self.config.join("metadata.json"), &self.metadatos)?;
        Ok(destino)
    }
    pub fn guardar_audio(&self, temporal: &Path, nombre: &str) -> Result<String, String> {
        self.publicar_archivo(temporal, &nombre_seguro(nombre), "ogg")
    }
    fn publicar_archivo(
        &self,
        origen: &Path,
        nombre: &str,
        extension: &str,
    ) -> Result<String, String> {
        // Ambos archivos están en la misma carpeta: el enlace publica sin sobrescribir otro nombre.
        for n in 0.. {
            let sufijo = if n == 0 {
                String::new()
            } else {
                format!(" ({n})")
            };
            let destino = self.carpeta.join(format!("{nombre}{sufijo}.{extension}"));
            match fs::hard_link(origen, &destino) {
                Ok(()) => {
                    fs::remove_file(origen).map_err(|e| e.to_string())?;
                    return Ok(destino.to_string_lossy().into_owned());
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
                Err(e) => return Err(e.to_string()),
            }
        }
        unreachable!("siempre existe un sufijo libre")
    }
}
pub fn nombre_seguro(nombre: &str) -> String {
    let nombre: String = nombre
        .trim()
        .chars()
        .map(|c| {
            if "/\\:*?\"<>|".contains(c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    if nombre.is_empty() || nombre == "." || nombre == ".." {
        "Grabación".into()
    } else {
        nombre
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    struct Temporal(PathBuf);
    impl Temporal {
        fn nueva() -> Self {
            let nonce = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("reloj posterior a 1970")
                .as_nanos();
            let ruta = std::env::temp_dir()
                .join(format!("grabadora-datos-{}-{nonce}", std::process::id()));
            fs::create_dir_all(&ruta).expect("carpeta temporal escribible");
            Self(ruta)
        }
        fn biblioteca(&self) -> Biblioteca {
            Biblioteca::abrir(self.0.join("config"), self.0.join("audio"))
                .expect("datos de prueba válidos")
        }
    }
    impl Drop for Temporal {
        fn drop(&mut self) {
            if let Err(e) = fs::remove_dir_all(&self.0) {
                eprintln!("No se pudieron retirar los datos de prueba: {e}");
            }
        }
    }
    #[test]
    fn renombrar_conserva_etiquetas_notas_transcripcion_y_favorita() {
        let t = Temporal::nueva();
        let mut b = t.biblioteca();
        let archivo = b.carpeta.join("original.ogg");
        fs::write(&archivo, b"audio").expect("archivo de prueba");
        b.guardar_meta(
            archivo.to_str().expect("UTF-8"),
            Metadatos {
                favorita: true,
                etiquetas: vec!["reunión".into()],
                notas: "Primera\nSegunda".into(),
                transcripcion: "Texto con ñ".into(),
            },
        )
        .expect("metadatos guardados");
        let ruta = b
            .renombrar(archivo.to_str().expect("UTF-8"), "Nueva grabación")
            .expect("archivo renombrado");
        assert!(!archivo.exists());
        assert!(Path::new(&ruta).exists());
        let b = t.biblioteca();
        let lista = b.listar().expect("biblioteca legible");
        assert_eq!(lista.len(), 1);
        assert!(lista[0].meta.favorita);
        assert_eq!(lista[0].meta.notas, "Primera\nSegunda");
        assert_eq!(lista[0].meta.transcripcion, "Texto con ñ");
        assert_eq!(lista[0].meta.etiquetas, ["reunión"]);
    }
    #[test]
    fn guardar_no_sobrescribe_otro_audio_ni_permite_salir_de_la_carpeta() {
        let t = Temporal::nueva();
        let b = t.biblioteca();
        fs::write(b.carpeta.join("Reunión.ogg"), b"anterior").expect("archivo existente");
        let temporal = b.carpeta.join(".temporal.ogg");
        fs::write(&temporal, b"nuevo").expect("archivo nuevo");
        let guardada = b
            .guardar_audio(&temporal, "Reunión")
            .expect("nombre alternativo");
        assert!(guardada.ends_with("Reunión (1).ogg"));
        assert_eq!(
            fs::read(b.carpeta.join("Reunión.ogg")).expect("archivo legible"),
            b"anterior"
        );
        let fuera = t.0.join("fuera.ogg");
        fs::write(&fuera, b"fuera").expect("archivo externo");
        assert!(b.comprobar_ruta(fuera.to_str().expect("UTF-8")).is_err());
        assert_eq!(nombre_seguro("../../otra"), ".._.._otra");
    }
    #[test]
    fn unos_metadatos_ilegibles_se_conservan_sin_sustituirlos_por_un_mapa_vacio() {
        let t = Temporal::nueva();
        let b = t.biblioteca();
        let ruta = b.config.join("metadata.json");
        fs::write(&ruta, b"{datos rotos").expect("archivo de prueba");
        assert!(Biblioteca::abrir(b.config, b.carpeta).is_err());
        assert_eq!(fs::read(ruta).expect("archivo conservado"), b"{datos rotos");
    }
    #[test]
    fn conserva_las_preferencias_tauri_y_las_claves_que_no_utiliza_gpui() {
        let t = Temporal::nueva();
        let mut b = t.biblioteca();
        fs::write(b.config.join("state.json"), br#"{"theme":"auto","otra":42,"settings":{"quality":"high","speed":1.5,"uiLang":"es","transModel":"/modelo.bin"}}"#).expect("estado Tauri");
        b = t.biblioteca();
        let mut a = b.ajustes();
        assert_eq!(a.calidad, "high");
        assert_eq!(a.velocidad, 1.5);
        a.autoguardar = true;
        b.guardar_ajustes(a).expect("ajustes guardados");
        let valor: serde_json::Value = leer(&b.config.join("state.json")).expect("JSON legible");
        assert_eq!(valor["otra"], 42);
        assert_eq!(valor["settings"]["uiLang"], "es");
        assert_eq!(valor["settings"]["transModel"], "/modelo.bin");
    }
    #[test]
    fn una_captura_de_un_proceso_terminado_se_muestra_para_poder_recuperarla() {
        let t = Temporal::nueva();
        let b = t.biblioteca();
        fs::write(
            b.carpeta.join(".grabando-0-interrumpida.ogg"),
            b"audio interrumpido",
        )
        .expect("captura antigua");
        fs::write(
            b.carpeta
                .join(format!(".grabando-{}-activa.ogg", std::process::id())),
            b"captura activa",
        )
        .expect("captura actual");
        let lista = b.listar().expect("biblioteca legible");
        assert_eq!(lista.len(), 1);
        assert_eq!(lista[0].nombre, "Grabación interrumpida");
    }
}
