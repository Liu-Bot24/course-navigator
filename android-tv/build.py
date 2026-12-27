"""Build from Android SDK 36 + Build Tools 35.0.0, JDK 17+ and Python 3.9+."""
import argparse
import hashlib
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
from urllib.request import urlopen
import zipfile

ROOT = Path(__file__).resolve().parent
PACKAGE = "dev.liuqi.coursenavigator.tv"


def run(*args):
    subprocess.run([str(a) for a in args], check=True)


def dependencies(cache):
    cache.mkdir(parents=True, exist_ok=True)
    for spec in json.loads((ROOT / "libraries.json").read_bytes()):
        group, name, version, kind = spec["coord"].split(":")
        path = cache / f"{name}-{version}.jar"
        if not path.exists():
            repo = ("https://dl.google.com/dl/android/maven2" if group.startswith("androidx.")
                    else "https://repo.maven.apache.org/maven2")
            url = f"{repo}/{group.replace('.', '/')}/{name}/{version}/{name}-{version}.{kind}"
            with urlopen(url, timeout=60) as f:
                data = f.read()
            if hashlib.sha256(data).hexdigest() != spec["sha256"]:
                raise ValueError("Unexpected dependency " + name)
            if kind == "aar":
                with zipfile.ZipFile(io.BytesIO(data)) as z:
                    data = z.read("classes.jar")
            if hashlib.sha256(data).hexdigest() != spec["classes"]:
                raise ValueError("Unexpected classes " + name)
            path.write_bytes(data)
        if hashlib.sha256(path.read_bytes()).hexdigest() != spec["classes"]:
            raise ValueError("Invalid cache entry " + name)
        yield path


def build(args):
    sdk = Path(args.sdk).resolve()
    android = sdk / "platforms/android-36/android.jar"
    tools = sdk / "build-tools/35.0.0"
    ext = ".exe" if os.name == "nt" else ""
    aapt = tools / ("aapt2" + ext)
    out = args.output.resolve()
    jars = list(dependencies(out / "libs"))
    with tempfile.TemporaryDirectory(dir=out) as work:
        temp = Path(work)
        classes, dex = temp / "classes", temp / "dex"
        classes.mkdir()
        dex.mkdir()
        res = temp / "res"
        shutil.copytree(ROOT / "res", res)
        raw = res / "drawable-nodpi"
        raw.mkdir()
        shutil.copyfile(ROOT.parent / "launcher/src-tauri/icons/icon.png", raw / "icon.png")
        run("java", "-Djava.awt.headless=true", "-Dfile.encoding=UTF-8", ROOT / "Banner.java",
            raw / "icon.png", raw / "banner.png")
        run(aapt, "compile", "--dir", res, "-o", temp / "res.zip")
        run(aapt, "link", "-I", android, "--manifest", ROOT / "AndroidManifest.xml",
            "--java", temp, "-o", temp / "base.apk", temp / "res.zip")
        run("javac", "-encoding", "UTF-8", "--release", "8", "-Xlint:-options",
            "-classpath", os.pathsep.join(map(str, [android, *jars])), "-d", classes,
            temp / PACKAGE.replace(".", "/") / "R.java", *sorted((ROOT / "src").glob("*.java")))
        run("java", "-Xmx2g", "-cp", tools / "lib/d8.jar", "com.android.tools.r8.D8", "--release",
            "--min-api", 26, "--lib", android, "--output", dex, *sorted(classes.rglob("*.class")), *jars)
        with zipfile.ZipFile(temp / "base.apk", "a", compression=zipfile.ZIP_DEFLATED) as apk:
            for f in dex.glob("*.dex"):
                apk.write(f, f.name)
            apk.write(ROOT / "NOTICES.txt", "assets/NOTICES.txt")
            apk.write(ROOT.parent / "LICENSE", "assets/LICENSE")
        unsigned = temp / "aligned.apk"
        run(tools / ("zipalign" + ext), "-p", "4", temp / "base.apk", unsigned)
        target = out / "CourseNavigatorTV-unsigned.apk"
        os.replace(unsigned, target)
        print(target)


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("--sdk", default=os.environ.get("ANDROID_HOME"), required="ANDROID_HOME" not in os.environ)
    p.add_argument("--output", type=Path, default=ROOT.parent / "output/tv")
    build(p.parse_args())
