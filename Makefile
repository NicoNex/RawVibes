# RawVibes — build, run and package.
#   make run FILE=photo.RW2     debug run, optionally opening a photo
#   make release / run-release  optimised build
#   make qt / run-qt            the Qt interface, optimised; qt-debug / run-qt-debug for a debug build
#   make swift / run-swift      the SwiftUI interface for macOS, optimised (Xcode, xcodegen); swift-debug / run-swift-debug
#   make install PREFIX=~/.local     the GTK interface; install-qt the Qt one (both share install-data)
#   make arch / arch-qt         build the Arch Linux package with makepkg: rawvibes (GTK) or rawvibes-qt (Qt)
#   make dmg / dmg-qt           build a macOS .dmg, GTK or Qt (run on macOS; dylibbundler / macdeployqt)
#   make dmg-swift              the SwiftUI interface's .dmg (Xcode, xcodegen, dylibbundler)
#   make setup-qt               the Qt interface's Windows installer (run in MSYS2 UCRT64, needs windeployqt6 and Inno Setup)
#   make pot                    refresh po/rawvibes.pot and merge it into po/*.po
#   make models                 fetch and convert the AI denoise weights (needs curl, unzip, python3 + onnx, numpy)

PREFIX  ?= /usr/local
DESTDIR ?=
CARGO   ?= cargo
FILE    ?=

APP_ID  := io.github.rawvibes.RawVibes
BIN     := rawvibes
VERSION := $(shell sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)
ARCHDIR := packaging/arch
LINGUAS := $(basename $(notdir $(wildcard po/*.po)))
MOS     := $(foreach l,$(LINGUAS),target/locale/$(l)/LC_MESSAGES/$(BIN).mo)
# RawNIND UtNet2 as darktable ships it (GPL-3.0 + CC-BY-4.0 weights, see models/README.md).
MODELS_URL := https://github.com/darktable-org/darktable-ai/releases/download/release-5.6.0/rawdenoise-nind.dtmodel
MODELS_SHA := d71b5f1e727c85a359e6f74dca9e2016c9d8fc3e2f7ac3e9b347d80ceca969af
MODELS     := $(foreach v,bayer linear,models/rawnind/$(v).bin models/rawnind/$(v).json)
DTMODEL    := target/models/rawdenoise-nind.dtmodel
# What SAM 3 makes of the AI masks' words, under its own licence.
SAM3       := models/sam3/prompts.bin models/sam3/LICENSE
# The graphs of the networks that deblur (tools/convert_deblur.py).
DEBLUR     := models/deblur/nafnet.onnx models/deblur/lakdnet.onnx
# The same networks as Core ML programs, in the macOS bundles and on iPadOS, which has no ONNX Runtime: SAM 3's image
# encoder (tools/convert_sam3_coreml.py), its decoder and the networks that deblur (tools/convert_coreml.py).
COREML     := $(wildcard models/sam3/coreml/* models/coreml/*/*)
# ONNX Runtime (MIT), which runs the AI masks' networks, for the macOS and Windows bundles: Linux has it as a
# package. On Windows the DirectML build, for any GPU, with the DirectML it needs.
ORT        := target/onnxruntime
ORT_MAC    := onnxruntime-osx-arm64-1.32.0.tgz
ORT_MAC_URL := https://github.com/microsoft/onnxruntime/releases/download/v1.32.0/$(ORT_MAC)
ORT_MAC_SHA := 8ddca23f532b9d4fbb279ba9b08dab6c0ac94fdc9aec2eb44a1db7049216c043
NUGET      := https://api.nuget.org/v3-flatcontainer
ORT_WIN    := microsoft.ml.onnxruntime.directml.1.24.4.nupkg
ORT_WIN_URL := $(NUGET)/microsoft.ml.onnxruntime.directml/1.24.4/$(ORT_WIN)
ORT_WIN_SHA := 57e9f11b73437bef7a309496135d4c1f96b1a8e9ddba60013fa27bfc1d788681
DML        := microsoft.ai.directml.1.15.4.nupkg
DML_URL    := $(NUGET)/microsoft.ai.directml/1.15.4/$(DML)
DML_SHA    := 4e7cb7ddce8cf837a7a75dc029209b520ca0101470fcdf275c1f49736a3615b9
# macOS: shasum (its sha256sum -c reads no stdin); Linux: sha256sum.
SHA256     := $(shell command -v shasum >/dev/null && echo shasum -a 256 || echo sha256sum)

.PHONY: all build run release run-release qt run-qt qt-debug run-qt-debug test check fmt clean install install-data install-gtk install-qt uninstall arch arch-qt dmg dmg-qt dmg-swift setup-qt pot locale models lensfun share-into android android-debug install-android install-android-debug run-android run-android-debug swift run-swift swift-debug run-swift-debug swift-icon

all: release

build: locale lensfun
	$(CARGO) build

run: locale lensfun
	$(CARGO) run -p $(BIN) -- $(FILE)

release: locale lensfun
	$(CARGO) build --release

run-release: locale lensfun
	$(CARGO) run --release -p $(BIN) -- $(FILE)

qt: locale lensfun
	$(CARGO) build --release -p $(BIN)-qt

run-qt: locale lensfun
	$(CARGO) run --release -p $(BIN)-qt -- $(FILE)

qt-debug: locale lensfun
	$(CARGO) build -p $(BIN)-qt

run-qt-debug: locale lensfun
	$(CARGO) run -p $(BIN)-qt -- $(FILE)

test:
	$(CARGO) test --workspace

check:
	$(CARGO) fmt --all --check
	$(CARGO) clippy --workspace --all-targets -- -D warnings
	$(CARGO) test --workspace

fmt:
	$(CARGO) fmt --all

locale: $(MOS)

# The lensfun database (CC-BY-SA 3.0) as JSON for the Lens section; none found, no profiles.
LENSFUN_DB ?= $(firstword $(wildcard /usr/share/lensfun/version_1 /opt/homebrew/share/lensfun/version_1 /usr/local/share/lensfun/version_1 /ucrt64/share/lensfun/version_1))
lensfun: target/lensfun.json

target/lensfun.json: tools/lensfun_db.py
	@if [ -n "$(LENSFUN_DB)" ]; then python3 -I tools/lensfun_db.py $(LENSFUN_DB) $@; \
	  else echo "lensfun database not found: no lens profiles"; fi

target/locale/%/LC_MESSAGES/$(BIN).mo: po/%.po
	@mkdir -p $(dir $@)
	msgfmt --check -o $@ $<

pot:
	xgettext -L Rust --from-code=UTF-8 -k --keyword=gettext --keyword='gettext!' \
	  --package-name=RawVibes -o po/$(BIN).pot gtk/src/*.rs qt/src/*.rs shell/src/*.rs shell/src/app/*.rs
	# The Qt interface's QML and the Swift app: tr("…") reads the same catalogue. JavaScript is near enough to Swift.
	xgettext -L JavaScript --from-code=UTF-8 -k --keyword=tr -j -o po/$(BIN).pot qt/qml/*.qml $$(find swift/RawVibes -name '*.swift' | sort)
	# The Android app's Kotlin, the same way; its tool table names sliders through p, d, d0 and hue.
	xgettext -L JavaScript --from-code=UTF-8 -k --keyword=tr --keyword=p --keyword=d --keyword=d0 --keyword=hue -j -o po/$(BIN).pot \
	  android/app/src/main/kotlin/com/niconex/rawvibes/*.kt
	for l in $(LINGUAS); do msgmerge -U --backup=none po/$$l.po po/$(BIN).pot; done

target/release/$(BIN):
	$(CARGO) build --release

models: $(MODELS)

# Downloaded unless already there (the PKGBUILD puts makepkg's copy there).
$(DTMODEL):
	mkdir -p target/models
	curl -LsS --fail -o $@.part $(MODELS_URL)
	mv $@.part $@

# One run writes every file; a failed one leaves none behind to look done.
$(MODELS) &: $(DTMODEL)
	test "$$($(SHA256) $(DTMODEL) | cut -d' ' -f1)" = $(MODELS_SHA) || { echo "$(DTMODEL): wrong checksum"; exit 1; }
	unzip -o -q $(DTMODEL) -d target/models
	python3 tools/convert_rawnind.py target/models/rawdenoise-nind models/rawnind || { rm -rf models/rawnind; exit 1; }

# $(1) downloaded from $(2) and checked against $(3).
fetch = mkdir -p $(dir $(1)) && curl -LsS --fail -o $(1).part $(2) && \
	test "$$($(SHA256) $(1).part | cut -d' ' -f1)" = $(3) && mv $(1).part $(1) || { echo "$(1): cannot download"; exit 1; }

$(ORT)/$(ORT_MAC):
	$(call fetch,$@,$(ORT_MAC_URL),$(ORT_MAC_SHA))
$(ORT)/$(ORT_WIN):
	$(call fetch,$@,$(ORT_WIN_URL),$(ORT_WIN_SHA))
$(ORT)/$(DML):
	$(call fetch,$@,$(DML_URL),$(DML_SHA))

# ONNX Runtime into the Frameworks folder $(1), its licence into $(2).
define ort_mac
	tar xzf $(ORT)/$(ORT_MAC) -C $(ORT)
	install -d $(1) $(2)
	install -m755 $(ORT)/$(ORT_MAC:.tgz=)/lib/libonnxruntime.dylib $(1)/
	install -m644 $(ORT)/$(ORT_MAC:.tgz=)/LICENSE $(ORT)/$(ORT_MAC:.tgz=)/ThirdPartyNotices.txt $(2)/
endef

# The SwiftUI app for the Mac; its build phase builds the Rust editor (release or debug, as the app) and copies
# the data in (share-into). FILE opens a photo.
SWIFTBUILD = cd swift && xcodegen generate --quiet && xcodebuild -quiet -project RawVibes.xcodeproj -scheme RawVibes \
	-configuration $(1) -destination 'platform=macOS' -derivedDataPath ../target/swift CODE_SIGNING_ALLOWED=NO build
SWIFTAPP = target/swift/Build/Products/$(1)/RawVibes.app

swift run-swift: CONF := Release
swift-debug run-swift-debug: CONF := Debug
swift swift-debug:
	$(call SWIFTBUILD,$(CONF))

run-swift: swift
run-swift-debug: swift-debug
run-swift run-swift-debug:
	open -a "$(CURDIR)/$(call SWIFTAPP,$(CONF))" $(FILE)

# The Android app (android/): `make android` builds the release APK into target/, `make install-android` puts it on the
# device adb sees (ADB="adb -s <serial>" picks one), `make run-android` starts it too; the -debug ones the same with a
# debug build (cargo's quick profile). ABIS=x86_64 for an emulator, arm64-v8a,x86_64 for both. Needs the Android SDK and
# NDK, cargo-ndk and the Rust targets. Its data comes from `make share-into RES=<assets> COREML=`.
ABIS     ?= arm64-v8a
ADB      ?= adb
APK_DIR  := android/app/build/outputs/apk
ANDROID_ID := com.niconex.rawvibes
GRADLE   := cd android && ./gradlew --no-daemon -Prawvibes.abis=$(ABIS)

android:
	$(GRADLE) assembleRelease
	install -Dm644 $(APK_DIR)/release/app-release.apk target/$(BIN)-$(VERSION)-android-arm64.apk

android-debug:
	$(GRADLE) assembleDebug

# -r keeps the app's data (settings, LUT folder); a release and a debug build signed with different keys do not install
# over each other: uninstall first (`$(ADB) uninstall $(ANDROID_ID)`).
install-android: android
	$(ADB) install -r $(APK_DIR)/release/app-release.apk

install-android-debug: android-debug
	$(ADB) install -r $(APK_DIR)/debug/app-debug.apk

run-android: install-android
	$(ADB) shell am start -n $(ANDROID_ID)/.MainActivity

run-android-debug: install-android-debug
	$(ADB) shell am start -n $(ANDROID_ID)/.MainActivity

# The Swift app's bundle data (swift/scripts/rust.sh): `make share-into RES=<Resources> FRAMEWORKS=<Frameworks>`, MAC=1 for the
# Mac, whose ONNX Runtime goes beside it in Frameworks, if downloaded.
share-into: locale lensfun
	$(call share_data,$(RES),$(COREML))
	$(if $(MAC),$(if $(wildcard $(ORT)/$(ORT_MAC)),$(call ort_mac,$(FRAMEWORKS),$(RES)/share/licenses/onnxruntime)))

# install-gtk and install-qt take the binaries as built (`make release` builds both).
install: release install-data install-gtk

install-gtk:
	install -Dm755 target/release/$(BIN) $(DESTDIR)$(PREFIX)/bin/$(BIN)
	install -Dm644 data/$(APP_ID).desktop $(DESTDIR)$(PREFIX)/share/applications/$(APP_ID).desktop
	$(REFRESH_CACHES)

install-qt:
	install -Dm755 target/release/$(BIN)-qt $(DESTDIR)$(PREFIX)/bin/$(BIN)-qt
	install -Dm644 data/$(APP_ID).Qt.desktop $(DESTDIR)$(PREFIX)/share/applications/$(APP_ID).Qt.desktop
	$(REFRESH_CACHES)

# A package manager refreshes these caches itself; a plain install must, or Open With misses the app.
REFRESH_CACHES = if [ -z "$(DESTDIR)" ]; then update-desktop-database -q $(PREFIX)/share/applications || true; \
	  gtk-update-icon-cache -q -t $(PREFIX)/share/icons/hicolor || true; fi

# What both interfaces read: translations, icons, the lens database and the AI models
# (when `make models` fetched them: no network here, packagers run it first).
install-data: locale lensfun
	$(call share_data,$(DESTDIR)$(PREFIX))
	install -Dm644 data/$(APP_ID).svg $(DESTDIR)$(PREFIX)/share/icons/hicolor/scalable/apps/$(APP_ID).svg
	install -Dm644 -t $(DESTDIR)$(PREFIX)/share/icons/hicolor/scalable/actions data/icons/hicolor/scalable/actions/*.svg
	install -Dm644 LICENSE $(DESTDIR)$(PREFIX)/share/licenses/$(BIN)/LICENSE
	if [ -f target/lensfun.json ]; then install -Dm644 LENSFUN.md $(DESTDIR)$(PREFIX)/share/licenses/$(BIN)/LENSFUN.md; fi

uninstall:
	rm -f $(DESTDIR)$(PREFIX)/bin/$(BIN) $(DESTDIR)$(PREFIX)/bin/$(BIN)-qt \
	      $(DESTDIR)$(PREFIX)/share/applications/$(APP_ID).desktop $(DESTDIR)$(PREFIX)/share/applications/$(APP_ID).Qt.desktop \
	      $(DESTDIR)$(PREFIX)/share/icons/hicolor/scalable/apps/$(APP_ID).svg \
	      $(addprefix $(DESTDIR)$(PREFIX)/share/icons/hicolor/scalable/actions/,$(notdir $(wildcard data/icons/hicolor/scalable/actions/*.svg))) \
	      $(foreach l,$(LINGUAS),$(DESTDIR)$(PREFIX)/share/locale/$(l)/LC_MESSAGES/$(BIN).mo)
	rm -rf $(DESTDIR)$(PREFIX)/share/licenses/$(BIN) $(DESTDIR)$(PREFIX)/share/$(BIN)

# Packages the committed HEAD (commit first!): one package, the interface and everything it needs.
arch: UI := gtk
arch: PKG := $(BIN)
arch-qt: UI := qt
arch-qt: PKG := $(BIN)-qt
arch arch-qt:
	git archive --format=tar.gz --prefix=$(BIN)-$(VERSION)/ -o $(ARCHDIR)/$(BIN)-$(VERSION).tar.gz HEAD
	sed -i 's/^pkgver=.*/pkgver=$(VERSION)/' $(ARCHDIR)/PKGBUILD
	cd $(ARCHDIR) && RAWVIBES_UI=$(UI) makepkg -sf --needed
	@echo "Install with: sudo pacman -U $(ARCHDIR)/$(PKG)-$(VERSION)-*.pkg.tar.zst"

# Self-contained .app: dylibbundler copies the linked dylibs, and the GTK runtime data
# (schemas, icon themes, pixbuf loaders) comes from Homebrew into the bundle; the
# launcher points GTK at it. Needs Homebrew gtk4, libadwaita, adwaita-icon-theme, jpeg-xl, cmake, nasm,
# librsvg, lensfun and dylibbundler.
APP  := target/RawVibes.app
BREW  = $(shell brew --prefix)
PIXBUF = lib/gdk-pixbuf-2.0/2.10.0
dmg: release models target/RawVibes.icns $(ORT)/$(ORT_MAC)
	rm -rf $(APP) target/dmg target/$(BIN)-$(VERSION).dmg
	install -d $(APP)/Contents/MacOS $(APP)/Contents/libs $(APP)/Contents/Resources $(APP)/Contents/share/glib-2.0/schemas
	install -m755 target/release/$(BIN) $(APP)/Contents/MacOS/$(BIN)-bin
	install -m755 packaging/macos/launcher $(APP)/Contents/MacOS/$(BIN)
	$(call plist,RawVibes,$(APP_ID),$(BIN)) > $(APP)/Contents/Info.plist
	$(call share_data,$(APP)/Contents,$(COREML))
	install -m644 $(BREW)/share/glib-2.0/schemas/gschemas.compiled $(APP)/Contents/share/glib-2.0/schemas/
	cp -RL $(BREW)/share/icons $(APP)/Contents/share/
	install -d $(APP)/Contents/share/icons/hicolor/scalable/actions
	install -m644 data/icons/hicolor/scalable/actions/*.svg $(APP)/Contents/share/icons/hicolor/scalable/actions/
	install -d $(APP)/Contents/$(PIXBUF)/loaders
	cp $(BREW)/$(PIXBUF)/loaders/*.so $(APP)/Contents/$(PIXBUF)/loaders/
	# Queried in Homebrew: the copies cannot load yet (librsvg via @rpath) and drop out of the cache.
	gdk-pixbuf-query-loaders $(BREW)/$(PIXBUF)/loaders/*.so \
	  | sed 's|$(BREW)/$(PIXBUF)|@CONTENTS@/$(PIXBUF)|g' > $(APP)/Contents/Resources/loaders.cache.in
	# dylibbundler asks on stdin for a library it cannot find: "quit" fails the build instead of hanging it.
	yes quit | dylibbundler -of -b -s $(BREW)/lib -d $(APP)/Contents/libs -p @executable_path/../libs/ -x $(APP)/Contents/MacOS/$(BIN)-bin \
	  $(foreach f,$(wildcard $(BREW)/$(PIXBUF)/loaders/*.so),-x $(APP)/Contents/$(PIXBUF)/loaders/$(notdir $(f)))
	cp target/RawVibes.icns $(APP)/Contents/Resources/
	$(call ort_mac,$(APP)/Contents/Frameworks,$(APP)/Contents/share/licenses/onnxruntime)
	# dylibbundler's install_name_tool edits break signatures; arm64 refuses to run unsigned code.
	codesign --force --deep -s - $(APP)
	install -d target/dmg
	cp -R $(APP) target/dmg/
	ln -s /Applications target/dmg/Applications
	install -m644 packaging/macos/README.txt target/dmg/README.txt
	$(call dmg_image,target/dmg,RawVibes,target/$(BIN)-$(VERSION).dmg)

# A compressed .dmg of folder $(1), its volume named $(2), at $(3). macOS 26 deprecates hdiutil create
# for diskutil image; older macOS (CI's runner may be one) has only hdiutil.
dmg_image = rm -f "$(3)" && if diskutil image create from --help >/dev/null 2>&1; \
	then diskutil image create from --format UDZO --volumeName "$(2)" $(1) "$(3)"; \
	else hdiutil create -volname "$(2)" -srcfolder $(1) -format UDZO "$(3)"; fi

# The Qt interface as a .app: macdeployqt brings Qt's frameworks and plugins, the QML modules
# the UI imports, and every other Homebrew library it links. Needs Homebrew qtdeclarative, qtsvg, gettext, jpeg-xl,
# cmake, nasm, librsvg and lensfun.
QTAPP := target/RawVibes-Qt.app
dmg-qt: qt models target/RawVibes.icns $(ORT)/$(ORT_MAC)
	rm -rf $(QTAPP) target/dmg-qt target/$(BIN)-qt-$(VERSION).dmg
	install -d $(QTAPP)/Contents/MacOS $(QTAPP)/Contents/Resources
	install -m755 target/release/$(BIN)-qt $(QTAPP)/Contents/MacOS/$(BIN)-qt
	$(call plist,RawVibes Qt,$(APP_ID).Qt,$(BIN)-qt) > $(QTAPP)/Contents/Info.plist
	cp target/RawVibes.icns $(QTAPP)/Contents/Resources/
	$(call share_data,$(QTAPP)/Contents,$(COREML))
	macdeployqt $(QTAPP) -qmldir=qt/qml
	$(call ort_mac,$(QTAPP)/Contents/Frameworks,$(QTAPP)/Contents/share/licenses/onnxruntime)
	codesign --force --deep -s - $(QTAPP)
	install -d target/dmg-qt
	cp -R $(QTAPP) target/dmg-qt/
	ln -s /Applications target/dmg-qt/Applications
	sed 's/RawVibes\.app/RawVibes-Qt.app/g' packaging/macos/README.txt > target/dmg-qt/README.txt
	$(call dmg_image,target/dmg-qt,RawVibes Qt,target/$(BIN)-qt-$(VERSION).dmg)

# The SwiftUI app as a .dmg: Xcode's build phase puts the data and ONNX Runtime in, dylibbundler the Homebrew
# libraries it links (libjxl) beside them in Frameworks. Needs Xcode, Homebrew xcodegen, jpeg-xl, gettext, lensfun and dylibbundler.
SWAPP := target/dmg-swift/RawVibes.app
dmg-swift: models $(ORT)/$(ORT_MAC)
	rm -rf target/dmg-swift target/$(BIN)-swift-$(VERSION).dmg
	$(call SWIFTBUILD,Release)
	install -d target/dmg-swift
	cp -R $(call SWIFTAPP,Release) $(SWAPP)
	yes quit | dylibbundler -of -b -s $(BREW)/lib -d $(SWAPP)/Contents/Frameworks -p @executable_path/../Frameworks/ \
	  -x $(SWAPP)/Contents/MacOS/RawVibes
	codesign --force --deep -s - $(SWAPP)
	ln -s /Applications target/dmg-swift/Applications
	install -m644 packaging/macos/README.txt target/dmg-swift/README.txt
	$(call dmg_image,target/dmg-swift,RawVibes,target/$(BIN)-swift-$(VERSION).dmg)

# The Qt interface for Windows, from an MSYS2 UCRT64 shell: windeployqt6 brings Qt and the QML
# modules, ldd every other UCRT64 DLL (the MinGW runtime, libjxl, libintl…), Inno Setup makes one .exe
# of it all. The AI models go in models/rawnind first (`make models`).
WINQT := target/RawVibes-Qt
setup-qt: qt $(ORT)/$(ORT_WIN) $(ORT)/$(DML)
	rm -rf $(WINQT) target/$(BIN)-qt-$(VERSION)-windows-setup.exe
	install -d $(WINQT)/bin
	cp target/release/$(BIN)-qt.exe $(WINQT)/bin/
	windeployqt6 --release --qmldir qt/qml --no-translations $(WINQT)/bin/$(BIN)-qt.exe
	# MSYS2's Qt looks for QML modules in share/qt6/qml, windeployqt6 puts them in bin/qml.
	printf '[Paths]\nQmlImports = qml\n' > $(WINQT)/bin/qt.conf
	# The icons are SVG: Qt's SVG plugins, which no linked module pulls in.
	p="$$(qtpaths6 --query QT_INSTALL_PLUGINS)"; for d in imageformats/qsvg iconengines/qsvgicon; do \
	  install -Dm644 "$$p/$$d.dll" $(WINQT)/bin/$$d.dll; done
	ldd $(WINQT)/bin/*.exe $$(find $(WINQT)/bin -name '*.dll') | awk '$$3 ~ /^\/ucrt64\// {print $$3}' \
	  | sort -u | xargs -r cp -n -t $(WINQT)/bin
	# Extracted, not in the ldd above: opened when an AI mask is first made.
	unzip -o -q -j $(ORT)/$(ORT_WIN) 'runtimes/win-x64/native/*.dll' -d $(WINQT)/bin
	unzip -o -q -j $(ORT)/$(DML) bin/x64-win/DirectML.dll -d $(WINQT)/bin
	install -d $(WINQT)/licenses/onnxruntime $(WINQT)/licenses/directml
	unzip -o -q -j $(ORT)/$(ORT_WIN) LICENSE ThirdPartyNotices.txt -d $(WINQT)/licenses/onnxruntime
	unzip -o -q -j $(ORT)/$(DML) LICENSE.txt ThirdPartyNotices.txt -d $(WINQT)/licenses/directml
	$(call share_data,$(WINQT))
	install -m644 LICENSE $(WINQT)/LICENSE.txt
	VERSION=$(VERSION) "$$(ls -d /c/Program\ Files*/Inno\ Setup*/ISCC.exe | tail -n1)" packaging/windows/setup.iss

# Info.plist for a bundle: $(1) its name, $(2) its identifier, $(3) its executable.
plist = sed -e 's/@VERSION@/$(VERSION)/g' -e 's/@NAME@/$(1)/g' -e 's/@ID@/$(2)/g' -e 's/@EXEC@/$(3)/g' packaging/macos/Info.plist

# What both interfaces read, into a bundle's share/ under $(1): the AI models (when fetched),
# the translations, the lens database and the files $(2).
define share_data
	for f in $(MODELS) $(SAM3) $(DEBLUR) $(2) models/README.md; do [ -f $$f ] || continue; install -d $(1)/share/$(BIN)/$$(dirname $$f) && \
	  install -m644 $$f $(1)/share/$(BIN)/$$f; done
	for l in $(LINGUAS); do install -d $(1)/share/locale/$$l/LC_MESSAGES && \
	  install -m644 target/locale/$$l/LC_MESSAGES/$(BIN).mo $(1)/share/locale/$$l/LC_MESSAGES/; done
	if [ -f target/lensfun.json ]; then install -d $(1)/share/$(BIN) && install -m644 target/lensfun.json $(1)/share/$(BIN)/; fi
endef

target/RawVibes.icns: data/$(APP_ID).svg
	install -d target/RawVibes.iconset
	# The macOS icon grid wants the margin the other platforms do without.
	sed 's/viewBox="[^"]*"/viewBox="0 0 128 128"/' $< > target/RawVibes-mac.svg
	for s in 16 32 128 256 512; do \
	  rsvg-convert -w $$s -h $$s target/RawVibes-mac.svg -o target/RawVibes.iconset/icon_$${s}x$${s}.png; \
	  rsvg-convert -w $$((s*2)) -h $$((s*2)) target/RawVibes-mac.svg -o target/RawVibes.iconset/icon_$${s}x$${s}@2x.png; done
	iconutil -c icns target/RawVibes.iconset -o $@

# The SwiftUI app's icons, kept in the repository (xcodegen needs the catalog before any build): iPadOS's
# square to the edges (the system rounds it), the Mac's with its grid's margin. Rerun when the SVG changes.
SWIFTICON := swift/RawVibes/Assets.xcassets/AppIcon.appiconset
swift-icon: data/$(APP_ID).svg
	install -d $(SWIFTICON)
	sed -e 's/viewBox="[^"]*"/viewBox="12 12 104 104"/' -e 's/rx="24"/rx="0"/' $< > target/RawVibes-ios.svg
	rsvg-convert -w 1024 -h 1024 -b '#17181c' target/RawVibes-ios.svg -o $(SWIFTICON)/ios.png
	sed 's/viewBox="[^"]*"/viewBox="0 0 128 128"/' $< > target/RawVibes-mac.svg
	for s in 16 32 128 256 512; do \
	  rsvg-convert -w $$s -h $$s target/RawVibes-mac.svg -o $(SWIFTICON)/mac-$$s.png; \
	  rsvg-convert -w $$((s*2)) -h $$((s*2)) target/RawVibes-mac.svg -o $(SWIFTICON)/mac-$$s@2x.png; done

clean:
	$(CARGO) clean
	rm -rf $(ARCHDIR)/src $(ARCHDIR)/pkg $(ARCHDIR)/*.tar.gz $(ARCHDIR)/*.pkg.tar.zst
