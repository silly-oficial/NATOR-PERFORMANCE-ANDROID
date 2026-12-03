#!/usr/bin/env bash
set -euo pipefail

sdk=${ANDROID_SDK_ROOT:?Android SDK is required}
tools="$sdk/build-tools/35.0.0"
platform="$sdk/platforms/android-34"
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
mkdir -p "$work/aidl" "$work/classes" "$work/dex"

fetch() {
    local name=$1 checksum=$2
    local artifact="$work/$name.aar"
    local coordinate="dev/rikka/shizuku/$name/13.1.5/$name-13.1.5.aar"
    local mirror
    for mirror in \
        https://repo.maven.apache.org/maven2 \
        https://maven-central.storage-download.googleapis.com/maven2 \
        https://repo1.maven.org/maven2
    do
        printf 'Baixando Shizuku %s de %s\n' "$name" "$mirror"
        if curl -fsSL --connect-timeout 10 --max-time 30 -o "$artifact" "$mirror/$coordinate" &&
            printf '%s  %s\n' "$checksum" "$artifact" | sha256sum --check -
        then
            unzip -p "$artifact" classes.jar > "$work/$name.jar"
            return
        fi
    done
    printf 'Falha ao obter uma cópia verificada de Shizuku %s.\n' "$name" >&2
    return 1
}

fetch aidl 33fe7191cdd69fcb66d649264f3b0c47acb2f3d6343afc05b98dbbff6f221963
fetch api 4def9bde498ef8626614c2fc5db9af4749c86f16f6c33e3f5658d35e70bab59b
fetch provider b0f18cd9812464ec171c53cac93a819fe411718a3965c311f01eb4de265381b3
fetch shared 4659642c9339be0a26e9c65bb8648f7ad6d8f4a465f557993ccbc78802381635

curl -fsSL --retry 3 -o "$work/annotation.jar" \
  https://dl.google.com/dl/android/maven2/androidx/annotation/annotation/1.3.0/annotation-1.3.0.jar
printf '%s  %s\n' 97dc45afefe3a1e421da42b8b6e9f90491477c45fc6178203e3a5e8a05ee8553 "$work/annotation.jar" | sha256sum --check -

"$tools/aidl" -p"$platform/framework.aidl" -Iandroid/aidl -o"$work/aidl" \
   android/aidl/com/crias/gameturbo/INatorShell.aidl
javac -Xlint:-options --release 8 -cp "$platform/android.jar:$work/api.jar:$work/aidl.jar:$work/shared.jar:$work/provider.jar:$work/annotation.jar" \
   -d "$work/classes" "$work/aidl/com/crias/gameturbo/INatorShell.java" android/java/com/crias/gameturbo/*.java
jar cf "$work/glue.jar" -C "$work/classes" .
"$tools/d8" --min-api 26 --lib "$platform/android.jar" --output "$work/dex" \
   "$work/glue.jar" "$work/api.jar" "$work/aidl.jar" "$work/shared.jar" "$work/provider.jar" "$work/annotation.jar"

if [[ ${1:-} == --check-bindings ]]; then
    test -s "$work/dex/classes.dex"
    exit
fi
output=${1:?Provide the output APK path}
rust_apk=target/debug/apk/NATOR-PERFORMANCE.apk
manifest=target/debug/apk/AndroidManifest.xml
python3 - "$manifest" "$work/AndroidManifest.xml" <<'PY'
import sys
import xml.etree.ElementTree as ET

namespace = "http://schemas.android.com/apk/res/android"
ET.register_namespace("android", namespace)

def android(**attributes):
    return {f"{{{namespace}}}{name}": value for name, value in attributes.items()}

tree = ET.parse(sys.argv[1])
manifest = tree.getroot()
application = manifest.find("application")
application.set(f"{{{namespace}}}hasCode", "true")
application.set(f"{{{namespace}}}allowBackup", "false")
activity = application.find("activity")
activity.set(f"{{{namespace}}}name", ".NatorActivity")
config_key = f"{{{namespace}}}configChanges"
config = activity.get(config_key, "").split("|")
activity.set(config_key, "|".join(dict.fromkeys([*filter(None, config), "density", "screenSize", "smallestScreenSize", "screenLayout"])))
ET.SubElement(manifest, "uses-permission", android(name="moe.shizuku.manager.permission.API_V23"))
queries = ET.SubElement(manifest, "queries")
ET.SubElement(queries, "package", android(name="moe.shizuku.privileged.api"))
launcher = ET.SubElement(queries, "intent")
ET.SubElement(launcher, "action", android(name="android.intent.action.MAIN"))
ET.SubElement(launcher, "category", android(name="android.intent.category.LAUNCHER"))
ET.SubElement(application, "meta-data", android(name="moe.shizuku.client.V3_SUPPORT", value="true"))
ET.SubElement(application, "provider", android(
    name="rikka.shizuku.ShizukuProvider",
    authorities=manifest.attrib["package"] + ".shizuku",
    exported="true",
    enabled="true",
    multiprocess="false",
    permission="android.permission.INTERACT_ACROSS_USERS_FULL",
))
tree.write(sys.argv[2], encoding="utf-8", xml_declaration=True)
PY

"$tools/aapt" package -f -M "$work/AndroidManifest.xml" -S res -I "$platform/android.jar" -F "$work/unsigned.apk"
unzip -q "$rust_apk" 'lib/*' -d "$work/dex"
native="$work/dex/lib/arm64-v8a/libnator_performance.so"
llvm_bin="${ANDROID_NDK_HOME:?Android NDK is required}/toolchains/llvm/prebuilt/linux-x86_64/bin"
before=$(wc -c < "$native")
"$llvm_bin/llvm-strip" --strip-unneeded "$native"
after=$(wc -c < "$native")
printf 'Biblioteca nativa: %s → %s bytes\n' "$before" "$after"
"$llvm_bin/llvm-readelf" -Wl "$native" |
    awk '$1 == "LOAD" { count++; if ($NF != "0x4000") bad=1 } END { exit (bad || !count) }'
"$llvm_bin/llvm-nm" --dynamic --defined-only "$native" > "$work/native-symbols.txt"
grep -q ' ANativeActivity_onCreate$' "$work/native-symbols.txt"
(
    cd "$work/dex"
    for dex in classes*.dex; do
        "$tools/aapt" add "$work/unsigned.apk" "$dex"
    done
    zip -q -0 -r "$work/unsigned.apk" lib
)
"$tools/zipalign" -P 16 -f 4 "$work/unsigned.apk" "$work/aligned.apk"
mkdir -p "$(dirname "$output")"
"$tools/apksigner" sign --ks "$HOME/.android/debug.keystore" --ks-pass pass:android \
    --ks-key-alias androiddebugkey --out "$output" "$work/aligned.apk"
"$tools/apksigner" verify "$output"
"$tools/zipalign" -c -P 16 4 "$output"
"$tools/aapt" dump xmltree "$output" AndroidManifest.xml > "$work/manifest.txt"
grep -q 'NatorActivity' "$work/manifest.txt"
grep -q 'ShizukuProvider' "$work/manifest.txt"
unzip -Z1 "$output" > "$work/apk-entries.txt"
grep -x 'classes.dex' "$work/apk-entries.txt"
apk_size=$(wc -c < "$output")
printf 'APK final: %s bytes\n' "$apk_size"
if (( apk_size > 16 * 1024 * 1024 )); then
    echo 'O APK ultrapassou 16 MiB.' >&2
    exit 1
fi
