"""Ventanas GPUI reales, audio sintético y contrato de Whisper simulado; no graba el micrófono físico."""
from pathlib import Path
import argparse
import json
import math
import os
import re
import struct
import subprocess
import tempfile
import time
import wave

RAIZ = Path(__file__).resolve().parents[1]

def probar(idioma, capturas):
    base = Path(tempfile.mkdtemp(prefix=f"grabadora-ui-{idioma}-"))
    config = base / "config"
    (config / "bookos").mkdir(parents=True)
    audio = base / "audio"
    carpeta = audio / "BookOS Recordings"
    carpeta.mkdir(parents=True)
    (config / "bookos/settings.json").write_text(json.dumps({"AppLanguage":idioma}))
    (config / "user-dirs.dirs").write_text(f'XDG_MUSIC_DIR="{audio}"\n')
    datos = config / "bookos-voicerecorder"
    datos.mkdir()
    heredada = carpeta / "Anterior.wav"
    with wave.open(str(heredada), "wb") as salida:
        salida.setnchannels(1)
        salida.setsampwidth(2)
        salida.setframerate(48000)
        salida.writeframes(b"".join(struct.pack("<h",int(8000*math.sin(2*math.pi*440*i/48000))) for i in range(96000)))
    (datos / "metadata.json").write_text(json.dumps({str(heredada):{"favorite":True,"tags":["antigua"],"notes":"Nota heredada con ñ","transcript":"Texto conservado"}}))
    (datos / "state.json").write_text(json.dumps({"theme":"auto","otra":42,"settings":{"quality":"high","transEngine":"whisper","transLang":"es","micDeviceId":"identificador-antiguo-webkit"}}))
    herramientas = base / "bin"
    herramientas.mkdir()
    whisper = herramientas / "whisper-cli"
    whisper.write_text('#!/usr/bin/python3\nimport sys,time,pathlib\ntime.sleep(.35)\npathlib.Path(sys.argv[sys.argv.index("-of")+1]+".txt").write_text("Transcripción simulada del contrato de Whisper")\n')
    whisper.chmod(0o755)
    orden = base / "orden.json"
    respuesta = orden.with_suffix(".respuesta")
    entorno = os.environ | {"XDG_CONFIG_HOME":str(config),"XDG_DATA_HOME":str(base/"datos"),"XDG_CACHE_HOME":str(base/"cache"),"BOOKOS_GRABADORA_CONTROL":str(orden),"BOOKOS_GRABADORA_AUDIO_PRUEBA":"1","PATH":str(herramientas)+os.pathsep+os.environ["PATH"]}
    registro = (base / "registro.log").open("w")
    app = subprocess.Popen([str(RAIZ / "target/debug/bookos-voicerecorder")],env=entorno,stdout=registro,stderr=registro)
    def enviar(**o):
        respuesta.unlink(missing_ok=True)
        auxiliar = base / "orden.tmp"
        auxiliar.write_text(json.dumps(o))
        auxiliar.replace(orden)
        limite = time.monotonic()+15
        while not respuesta.exists():
            if app.poll() is not None or time.monotonic()>limite:
                raise AssertionError((base/"registro.log").read_text())
            time.sleep(.025)
        e = json.loads(respuesta.read_text())
        if "error_prueba" in e:
            raise AssertionError(e)
        return e
    def estado():
        return enviar(accion="estado")
    def esperar(predicado):
        limite = time.monotonic()+10
        while time.monotonic()<limite:
            e = estado()
            if predicado(e):
                return e
            time.sleep(.05)
        raise AssertionError(e)
    def tecla(tecla):
        enviar(accion="tecla",tecla=tecla)
    def captura(nombre):
        if not capturas:
            return
        enviar(accion="activar")
        time.sleep(.2)
        r=subprocess.run(["gdbus","call","--session","--dest","org.bookos.portal.desktop","--object-path","/org/freedesktop/portal/desktop","--method","org.freedesktop.impl.portal.Screenshot.Screenshot","/org/freedesktop/portal/desktop/request/grabadora/prueba","bookos-voicerecorder","","{}"],capture_output=True,text=True,check=True,timeout=8)
        origen=Path(re.search("file://([^']+)",r.stdout)[1])
        destino=base/(nombre+".png")
        destino.write_bytes(origen.read_bytes())
        print(destino,flush=True)
    try:
        e=esperar(lambda e:not e["cargando"])
        assert e["ingles"] == (idioma=="en"),e
        assert len(e["grabaciones"])==1,e
        assert e["grabaciones"][0]["meta"]["favorite"],e
        assert e["grabaciones"][0]["meta"]["transcript"]=="Texto conservado",e
        assert e["error"] is None,e
        enviar(accion="activar")
        enviar(accion="seleccionar",ruta=str(heredada))
        esperar(lambda e:e["duracion"]>1000)
        enviar(accion="reproducir")
        esperar(lambda e:e["reproduciendo"] and e["posicion"]>80)
        enviar(accion="reproducir")
        esperar(lambda e:not e["reproduciendo"])
        tecla("secondary-r")
        esperar(lambda e:e["fase"]=="Grabando" and e["transcurrido"]>180)
        tecla("secondary-p")
        e=esperar(lambda e:e["fase"]=="Pausada")
        antes=e["transcurrido"]
        time.sleep(.18)
        assert estado()["transcurrido"]==antes
        tecla("secondary-p")
        esperar(lambda e:e["fase"]=="Grabando" and e["transcurrido"]>400)
        tecla("secondary-enter")
        esperar(lambda e:e["fase"]=="SinGuardar")
        enviar(accion="guardar",nombre="Audio de prueba")
        e=esperar(lambda e:len(e["grabaciones"])==2 and e["fase"]=="Inactiva")
        nueva=next(g for g in e["grabaciones"] if g["nombre"]=="Audio de prueba")
        ruta=nueva["ruta"]
        prueba=subprocess.run(["ffprobe","-v","error","-show_entries","stream=codec_name","-of","json",ruta],capture_output=True,text=True,check=True)
        assert json.loads(prueba.stdout)["streams"][0]["codec_name"]=="opus"
        enviar(accion="transcribir")
        esperar(lambda e:e["ocupado"])
        e=esperar(lambda e:not e["ocupado"] and any(g["meta"]["transcript"]=="Transcripción simulada del contrato de Whisper" for g in e["grabaciones"]))
        for campo,texto in [("etiquetas","trabajo, prueba"),("notas","Primera línea\nSegunda línea con ñ"),("transcripcion","Transcripción editada")]:
            enviar(accion="texto",campo=campo,texto=texto)
        enviar(accion="guardar_detalles")
        esperar(lambda e:any(g["meta"]["tags"]==["trabajo","prueba"] for g in e["grabaciones"]))
        enviar(accion="favorita")
        esperar(lambda e:any(g["ruta"]==ruta and g["meta"]["favorite"] for g in e["grabaciones"]))
        enviar(accion="renombrar",nombre="Renombrada")
        e=esperar(lambda e:any(g["nombre"]=="Renombrada" for g in e["grabaciones"]))
        renombrada=next(g for g in e["grabaciones"] if g["nombre"]=="Renombrada")
        assert renombrada["meta"]["notes"]=="Primera línea\nSegunda línea con ñ",renombrada
        assert renombrada["meta"]["transcript"]=="Transcripción editada",renombrada
        captura("grabacion-y-biblioteca")
        enviar(accion="configurar")
        captura("ajustes")
        enviar(accion="configurar")
        tecla("secondary-r")
        esperar(lambda e:e["fase"]=="Grabando" and e["transcurrido"]>300)
        orden.write_text('{"accion":"cerrar"}')
        assert app.wait(timeout=8)==0
        guardadas=[p for p in carpeta.glob("*.ogg") if not p.name.startswith(".")]
        assert len(guardadas)==2, list(carpeta.iterdir())
        app=subprocess.Popen([str(RAIZ / "target/debug/bookos-voicerecorder")],env=entorno,stdout=registro,stderr=registro)
        e=esperar(lambda e:not e["cargando"] and len(e["grabaciones"])==3)
        assert e["error"] is None,e
        assert next(g for g in e["grabaciones"] if g["nombre"]=="Renombrada")["meta"]["favorite"]
        valor=json.loads((datos/"state.json").read_text())
        assert valor["otra"]==42
        print(f"Grabadora ({idioma}): audio nativo, pausa, reproducción, datos Tauri, metadatos, contrato de transcripción y cierre grabando correctos",flush=True)
    finally:
        if app.poll() is None:
            orden.write_text('{"accion":"cerrar"}')
            try:
                app.wait(timeout=8)
            except subprocess.TimeoutExpired:
                app.terminate()
                app.wait(timeout=5)
        registro.close()
        print("Evidencias:",base,flush=True)

if __name__=="__main__":
    parser=argparse.ArgumentParser(description="Pruebas de ventana y audio con datos temporales")
    parser.add_argument("--capturas",action="store_true")
    opciones=parser.parse_args()
    probar("es",opciones.capturas)
    probar("en",opciones.capturas)
