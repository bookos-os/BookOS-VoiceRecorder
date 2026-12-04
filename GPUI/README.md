# Grabadora de voz — GPUI

Puerto nativo de la Grabadora de BookOS. Conserva la versión Tauri en el directorio padre.
Captura audio con GStreamer/PulseAudio en Ogg Opus mono de 48 kHz, permite pausar,
reanudar, reproducir, buscar, cambiar la velocidad y repetir. Incluye favoritas,
búsqueda, etiquetas, notas, transcripción editable y ajustes en castellano e inglés.

## Compilar y ejecutar

```sh
cargo build --locked
./target/debug/bookos-voicerecorder
```

Necesita las dependencias de compilación de GPUI del árbol BookOS y GStreamer 1.0.
En ejecución usa los complementos base/good de GStreamer, un servidor PulseAudio
(o PipeWire Pulse), `pactl` y `xdg-open`. FFmpeg se usa para la transcripción;
Whisper.cpp o Vosk y sus modelos son opcionales y no se descargan automáticamente.
El selector de modelos utiliza el portal de BookOS Explorer.

`./empaquetar.sh` compila en release y prepara el RPM en `../../Build/bookos-voicerecorder`;
no instala el paquete. Conserva el nombre del ejecutable y el icono de Tauri.

## Datos y recuperación

Comparte `bookos-voicerecorder` en el directorio de configuración XDG y
`BookOS Recordings` en Música con la versión Tauri: conserva nombres de propiedades
JSON, notas, etiquetas, favoritas, transcripciones y ajustes desconocidos.
No se deben abrir ambas versiones simultáneamente sobre esos mismos datos.

Los JSON se sustituyen de forma atómica; un JSON corrupto se comunica como error y
no se sobrescribe. Renombrar conserva los metadatos y nunca sustituye un audio homónimo.
Al cerrar normalmente durante una captura, se finaliza y guarda aunque el guardado
automático esté desactivado. Tras un cierre abrupto aparecen los temporales huérfanos
como «Grabación interrumpida»; esto no garantiza que un archivo truncado sea reproducible.
La transcripción se ejecuta fuera del hilo de interfaz; cerrar durante ese trabajo
espera a que termine el proceso externo.

## Comprobaciones

```sh
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo build --locked --features pruebas-ui
python3 tests/flujos_ui.py --capturas
```

Seis pruebas comprueban audio Opus real con pausa/reanudación, metadatos compatibles,
colisiones de nombres, protección de JSON corrupto, ajustes desconocidos y temporales
huérfanos. El flujo de ventana en castellano e inglés verifica reproducción, edición,
guardado, reinicio y cierre mientras se graba. Usa audio sintético y una salida de
reproducción muda: no certifica el micrófono ni los altavoces físicos.
La transcripción del flujo usa un sustituto local de Whisper para comprobar el
contrato y la persistencia; no certifica reconocimiento con un modelo real.

La característica `pruebas-ui` habilita el control local y el audio sintético;
no se incluye en la compilación normal ni en el RPM. Iconos de controles reutilizados
del árbol BookOS (Heroicons); icono de aplicación conservado de Tauri.
