#!/bin/bash
# 맥용 앱과 dmg를 만든다. 맥에서만 돌아간다: native/mac.sh → native/target/mac/BetterMS-native_버전_mac.dmg
set -euo pipefail
cd "$(dirname "$0")"
v=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
export MACOSX_DEPLOYMENT_TARGET=11.0

# 이 맥에 맞는 것만 만든다. CI의 맥이 애플 실리콘이라 나눠 주는 것도 애플 실리콘용이다.
t=$(rustc -vV | sed -n 's/^host: //p')
# metal 컴파일러는 Xcode에만 있다. 없으면 앱이 켜질 때 셰이더를 만든다.
xcrun metal --version >/dev/null 2>&1 && with=() || with=(--features gpui_platform/runtime_shaders)
cargo build --release --locked --target "$t" ${with[@]+"${with[@]}"}
out=target/mac
app=$out/dmg/BetterMS.app
rm -rf "$out"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$out/icon.iconset"
cp "target/$t/release/betterms-native" "$app/Contents/MacOS/"
cp ../THIRD_PARTY.md "$app/Contents/Resources/"

# Windows 아이콘에 든 PNG를 그대로 꺼내 쓴다.
python3 - ../icons/icon.ico "$out/icon.iconset" <<'PY'
import struct, sys
b = open(sys.argv[1], "rb").read()
for i in range(struct.unpack_from("<H", b, 4)[0]):
    w, size, at = b[6 + i * 16] or 256, *struct.unpack_from("<II", b, 14 + i * 16)
    for name in {16: ["16x16"], 32: ["16x16@2x", "32x32"], 64: ["32x32@2x"], 128: ["128x128"], 256: ["128x128@2x", "256x256"]}.get(w, []):
        open(f"{sys.argv[2]}/icon_{name}.png", "wb").write(b[at:at + size])
PY
iconutil -c icns -o "$app/Contents/Resources/icon.icns" "$out/icon.iconset"

# "다음으로 열기"에 올릴 확장자는 Windows 설치 프로그램의 목록(EachExt)을 같이 쓴다.
exts=$(sed -n 's/.*${DO} "\(.*\)".*/<string>\1<\/string>/p' ../installer.nsh | tr -d '\n')
cat > "$app/Contents/Info.plist" <<XML
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>com.betterms.native</string>
<key>CFBundleName</key><string>BetterMS</string>
<key>CFBundleDisplayName</key><string>BetterMS</string>
<key>LSHasLocalizedDisplayName</key><true/>
<key>CFBundleExecutable</key><string>betterms-native</string>
<key>CFBundleIconFile</key><string>icon</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$v</string>
<key>CFBundleVersion</key><string>$v</string>
<key>CFBundleDevelopmentRegion</key><string>ko</string>
<key>CFBundleLocalizations</key><array><string>ko</string></array>
<key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
<key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
<key>NSHighResolutionCapable</key><true/>
<key>CFBundleDocumentTypes</key><array><dict>
<key>CFBundleTypeName</key><string>문서</string>
<key>CFBundleTypeRole</key><string>Editor</string>
<key>LSHandlerRank</key><string>Alternate</string>
<key>CFBundleTypeExtensions</key><array>$exts</array>
</dict></array>
</dict></plist>
XML
# 파일 이름은 BetterMS.app 그대로다. 전 버전이 이 이름으로 꺼내 바꾸고, 새로 받은 사람도 앱이 둘이 되지 않는다. 보이는 이름만 여기서 바꾼다.
mkdir "$app/Contents/Resources/ko.lproj"
printf '%s\n' 'CFBundleName = "Papertab";' 'CFBundleDisplayName = "Papertab";' > "$app/Contents/Resources/ko.lproj/InfoPlist.strings"
plutil -lint "$app/Contents/Info.plist" "$app/Contents/Resources/ko.lproj/InfoPlist.strings"

# shortcut: 애플 개발자 계정이 없어 임시로만 서명한다. 받는 사람이 처음 한 번 허락해야 열린다. 계정이 생기면 그 서명과 공증으로 바꾼다.
# 내려받은 파일에 붙는 표시가 남아 있으면 서명이 되지 않는다.
xattr -cr "$app"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
ln -s /Applications "$out/dmg/Applications"
hdiutil create -quiet -volname Papertab -srcfolder "$out/dmg" -format UDZO "$out/BetterMS-native_${v}_mac.dmg"
ls -l "$out"/*.dmg
lipo -info "$app/Contents/MacOS/betterms-native"
