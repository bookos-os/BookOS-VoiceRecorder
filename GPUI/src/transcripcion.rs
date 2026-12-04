use serde::Serialize;
use std::{fs, path::PathBuf, process::Command};
#[derive(Serialize, Clone)]
pub struct Motor {
    pub id: String,
    pub nombre: String,
    pub disponible: bool,
    pub ruta: String,
}

fn buscar_ejecutable(name: &str) -> String {
    if let Ok(path) = std::env::var("PATH") {
        for dir in path.split(':') {
            let mut p = PathBuf::from(dir);
            p.push(name);
            if p.is_file() {
                return p.to_string_lossy().into_owned();
            }
        }
    }
    String::new()
}

pub fn motores() -> Vec<Motor> {
    let candidates: [(&str, &str, &[&str]); 4] = [
        ("whisper", "Whisper.cpp (whisper-cli)", &["whisper-cli"]),
        (
            "whisper-main",
            "Whisper.cpp (main)",
            &["whisper-main", "whisper"],
        ),
        ("vosk", "Vosk (vosk-transcriber)", &["vosk-transcriber"]),
        ("vosk-py", "Vosk (python -m vosk)", &["vosk"]),
    ];
    let mut out = Vec::new();
    for (id, name, bins) in candidates {
        let mut found = String::new();
        for b in bins {
            let p = buscar_ejecutable(b);
            if !p.is_empty() {
                found = p;
                break;
            }
        }
        out.push(Motor {
            id: id.into(),
            nombre: name.into(),
            disponible: !found.is_empty(),
            ruta: found,
        });
    }
    out
}

fn convert_to_wav16k(input: &PathBuf) -> Result<PathBuf, String> {
    let mut out = std::env::temp_dir();
    out.push(format!(
        "bookos-rec-{}-{}.wav",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos()
    ));
    let _ = fs::remove_file(&out);
    let status = Command::new("ffmpeg")
        .args(["-y", "-i"])
        .arg(input)
        .args(["-ar", "16000", "-ac", "1", "-c:a", "pcm_s16le"])
        .arg(&out)
        .output()
        .map_err(|e| format!("ffmpeg requerido para transcribir: {}", e))?;
    if !status.status.success() {
        return Err(format!(
            "ffmpeg fallo: {}",
            String::from_utf8_lossy(&status.stderr)
        ));
    }
    Ok(out)
}

pub fn transcribir(
    path: String,
    engine: String,
    model_path: String,
    language: String,
) -> Result<String, String> {
    let src = PathBuf::from(&path);
    let wav = convert_to_wav16k(&src)?;
    let lang = if language.trim().is_empty() {
        "auto".into()
    } else {
        language
    };

    let resultado = (|| {
        let text = match engine.as_str() {
            "whisper" | "whisper-main" => {
                let bin = motores()
                    .into_iter()
                    .find(|m| m.id == engine && m.disponible)
                    .map(|m| m.ruta)
                    .ok_or("No se encuentra el motor de transcripción")?;
                let mut cmd = Command::new(&bin);
                cmd.arg("-f")
                    .arg(&wav)
                    .args(["-l", &lang, "-otxt", "-of"])
                    .arg(wav.with_extension(""));
                if !model_path.trim().is_empty() {
                    cmd.args(["-m", &model_path]);
                }
                let out = cmd
                    .output()
                    .map_err(|e| format!("Ejecutando {}: {}", bin, e))?;
                if !out.status.success() {
                    let err = String::from_utf8_lossy(&out.stderr);
                    let hint = if err.contains("model") || err.contains("ggml") {
                        "\n\nSelecciona un modelo .bin en Ajustes → Transcripción → Modelo.\nDescarga uno de https://huggingface.co/ggerganov/whisper.cpp"
                    } else {
                        ""
                    };
                    return Err(format!("{} fallo: {}{}", bin, err, hint));
                }
                let txt_path = wav.with_extension("txt");
                let s = fs::read_to_string(&txt_path)
                    .unwrap_or_else(|_| String::from_utf8_lossy(&out.stdout).into_owned());
                let _ = fs::remove_file(&txt_path);
                s
            }
            "vosk" => {
                let model_arg = if model_path.trim().is_empty() {
                    vec![]
                } else {
                    vec!["-m".to_string(), model_path]
                };
                let mut cmd = Command::new("vosk-transcriber");
                cmd.arg("-i").arg(&wav).arg("-o").arg("-");
                for a in &model_arg {
                    cmd.arg(a);
                }
                let out = cmd
                    .output()
                    .map_err(|e| format!("vosk-transcriber: {}", e))?;
                if !out.status.success() {
                    return Err(format!(
                        "vosk fallo: {}",
                        String::from_utf8_lossy(&out.stderr)
                    ));
                }
                String::from_utf8_lossy(&out.stdout).into_owned()
            }
            "vosk-py" => {
                if model_path.trim().is_empty() {
                    return Err("Selecciona ruta de modelo Vosk en ajustes".into());
                }
                // Las rutas van por sys.argv y no dentro del código: un nombre de
                // archivo con una comilla ejecutaba Python arbitrario.
                let script = "import sys, json, wave\n\
                 from vosk import Model, KaldiRecognizer\n\
                 m = Model(sys.argv[1])\n\
                 wf = wave.open(sys.argv[2],'rb')\n\
                 rec = KaldiRecognizer(m, wf.getframerate())\n\
                 rec.SetWords(False)\n\
                 out=[]\n\
                 while True:\n\
                  d = wf.readframes(4000)\n\
                  if len(d)==0: break\n\
                  if rec.AcceptWaveform(d):\n\
                   out.append(json.loads(rec.Result()).get('text',''))\n\
                 out.append(json.loads(rec.FinalResult()).get('text',''))\n\
                 print('\\n'.join([x for x in out if x]))";
                let out = Command::new("python3")
                    .arg("-c")
                    .arg(script)
                    .arg(&model_path)
                    .arg(&wav)
                    .output()
                    .map_err(|e| format!("python3 -m vosk: {}", e))?;
                if !out.status.success() {
                    return Err(format!(
                        "vosk-py fallo: {}",
                        String::from_utf8_lossy(&out.stderr)
                    ));
                }
                String::from_utf8_lossy(&out.stdout).into_owned()
            }
            _ => return Err(format!("Motor desconocido: {}", engine)),
        };

        Ok(text.trim().to_string())
    })();
    for temporal in [&wav, &wav.with_extension("txt")] {
        if let Err(e) = fs::remove_file(temporal)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            eprintln!("No se pudo retirar el temporal de transcripción: {e}");
        }
    }
    resultado
}
