"""Makes crates/core/src/study/licences.txt: the usual licence of open libraries.

Run it from Basira's folder:  py scripts\\make_licences.py
It reads package lists that are already on this computer (Rust crates and npm
packages with their own licence line) and adds the short list below. Only names
and licence names are kept.
"""
import json
import pathlib
import re
import tomllib

# A name that ends with * stands for everything that starts like that.
KNOWN = """
go golang.org/x/* BSD-3-Clause
go google.golang.org/protobuf BSD-3-Clause
go google.golang.org/* Apache-2.0
go go.opentelemetry.io/* Apache-2.0
go go.uber.org/* MIT
go go.mongodb.org/* Apache-2.0
go gopkg.in/yaml.v3 MIT and Apache-2.0
go gopkg.in/yaml.v2 Apache-2.0
go gvisor.dev/* Apache-2.0
go k8s.io/* Apache-2.0
go sigs.k8s.io/* Apache-2.0
go modernc.org/* BSD-3-Clause
go charm.land/* MIT
go golang.zx2c4.com/* MIT
go tailscale.com* BSD-3-Clause
go github.com/tailscale/* BSD-3-Clause
go github.com/charmbracelet/* MIT
go github.com/muesli/* MIT
go github.com/mattn/* MIT
go github.com/mitchellh/* MIT
go github.com/fatih/* MIT
go github.com/cli/* MIT
go github.com/go-openapi/* Apache-2.0
go github.com/sigstore/* Apache-2.0
go github.com/in-toto/* Apache-2.0
go github.com/docker/* Apache-2.0
go github.com/opencontainers/* Apache-2.0
go github.com/containerd/* Apache-2.0
go github.com/distribution/* Apache-2.0
go github.com/prometheus/* Apache-2.0
go github.com/go-logr/* Apache-2.0
go github.com/hashicorp/* MPL-2.0
go github.com/aws/* Apache-2.0
go github.com/Azure/* MIT
go github.com/spf13/cobra Apache-2.0
go github.com/spf13/pflag BSD-3-Clause
go github.com/spf13/viper MIT
go github.com/spf13/cast MIT
go github.com/spf13/afero Apache-2.0
go github.com/google/uuid BSD-3-Clause
go github.com/google/go-cmp BSD-3-Clause
go github.com/google/btree Apache-2.0
go github.com/google/shlex Apache-2.0
go github.com/google/go-containerregistry Apache-2.0
go github.com/google/certificate-transparency-go Apache-2.0
go github.com/gorilla/* BSD-3-Clause or BSD-2-Clause
go github.com/klauspost/compress BSD-3-Clause and others
go github.com/cespare/xxhash* MIT
go github.com/pkg/errors BSD-2-Clause
go github.com/sirupsen/logrus MIT
go github.com/stretchr/testify MIT
go github.com/gin-gonic/* MIT
go github.com/inconshreveable/mousetrap Apache-2.0
go github.com/grpc-ecosystem/grpc-gateway* BSD-3-Clause
go github.com/dustin/go-humanize MIT
go github.com/alecthomas/chroma* MIT
go github.com/yuin/goldmark MIT
go github.com/rivo/uniseg MIT
go github.com/joho/godotenv MIT
go github.com/shopspring/decimal MIT
go github.com/Masterminds/semver* MIT
go github.com/Masterminds/sprig* MIT
go github.com/godbus/dbus* BSD-2-Clause
go github.com/miekg/dns BSD-3-Clause
go github.com/coder/websocket ISC
go github.com/cenkalti/backoff* MIT
go github.com/lucasb-eyer/go-colorful MIT
go github.com/go-viper/mapstructure* MIT
go github.com/microcosm-cc/bluemonday BSD-3-Clause
go github.com/shurcooL/* MIT
net Avalonia* MIT
net AvaloniaEdit* MIT
net Autofac* MIT
net CommunityToolkit.* MIT
net Dapper* Apache-2.0
net Dock.* MIT
net ExCSS MIT
net HarfBuzzSharp* MIT
net Humanizer* MIT
net ICSharpCode.* MIT
net Iced MIT
net K4os.* MIT
net McMaster.Extensions.* Apache-2.0
net MicroCom.* MIT
net Microsoft.Extensions.* MIT
net Microsoft.NETCore.* MIT
net Microsoft.CodeAnalysis* MIT
net Microsoft.DiaSymReader* MIT
net Microsoft.Data.Sqlite* MIT
net Mono.Cecil* MIT
net Newtonsoft.Json MIT
net NLog* BSD-3-Clause
net NuGet.* Apache-2.0
net Polly* BSD-3-Clause
net RestSharp Apache-2.0
net Serilog* Apache-2.0
net SharpCompress MIT
net SkiaSharp* MIT
net Svg.Skia MIT
net System.* MIT
net TextMateSharp* MIT
net Tmds.DBus* MIT
net Xaml.Behaviors.* MIT
npm @types/* MIT
npm @vscode/* MIT
npm @xterm/* MIT
npm @azure/* MIT
npm @babel/* MIT
npm @tiptap/* MIT
npm @codemirror/* MIT
npm @lezer/* MIT
npm @radix-ui/* MIT
npm @tanstack/* MIT
npm electron MIT
npm electron-updater MIT
npm electron-store MIT
npm electron-log MIT
npm jquery MIT
npm vue MIT
npm axios MIT
npm lodash MIT
npm lodash.* MIT
npm moment MIT
npm dayjs MIT
npm howler MIT
npm socket.io-client MIT
npm express MIT
npm ws MIT
npm marked MIT
npm highlight.js BSD-3-Clause
npm chart.js MIT
npm d3 ISC
npm d3-* ISC
npm three MIT
npm pdfjs-dist Apache-2.0
npm better-sqlite3 MIT
npm node-hid MIT or BSD
npm serialport MIT
npm vscode-* MIT
npm undici MIT
npm yauzl MIT
npm typescript Apache-2.0
rust iced_* MIT
rust cosmic-text MIT OR Apache-2.0
rust image MIT OR Apache-2.0
rust gif MIT OR Apache-2.0
rust tiff MIT
rust lyon_* MIT OR Apache-2.0
rust naga MIT OR Apache-2.0
rust wgpu* MIT OR Apache-2.0
rust rodio MIT OR Apache-2.0
rust cpal Apache-2.0
rust symphonia* MPL-2.0
rust skrifa MIT OR Apache-2.0
rust read-fonts MIT OR Apache-2.0
rust pulldown-cmark* MIT
rust tiny-skia* BSD-3-Clause
rust bytemuck Zlib OR Apache-2.0 OR MIT
rust arrayvec MIT OR Apache-2.0
rust ash MIT OR Apache-2.0
rust pcap MIT OR Apache-2.0
rust ctrlc MIT OR Apache-2.0
rust half MIT OR Apache-2.0
rust confy MIT
rust plotters MIT
rust maxminddb ISC
rust etherparse MIT OR Apache-2.0
rust slotmap Zlib
rust windows* MIT OR Apache-2.0
dll 7z LGPL-2.1 and others
dll accessiblemarshal MPL-2.0
dll amdhip64* MIT
dll av_libglesv2 BSD-3-Clause
dll avcodec* LGPL-2.1 or GPL
dll avformat* LGPL-2.1 or GPL
dll avutil* LGPL-2.1 or GPL
dll brotli* MIT
dll bz2 bzip2 (like BSD)
dll cares MIT
dll charset* LGPL-2.1
dll chrome_elf* BSD-3-Clause
dll comerr* MIT
dll concrt140* Microsoft, closed source
dll conpty* MIT
dll coreclr* MIT
dll cublas* NVIDIA, closed source
dll cudart* NVIDIA, closed source
dll d3dcompiler* Microsoft, closed source
dll dxcompiler* NCSA
dll dxil* Microsoft, closed source
dll e_sqlite3* public domain
dll ffmpeg* LGPL-2.1 or GPL
dll freebl3 MPL-2.0
dll ggml* MIT
dll gio-2* LGPL-2.1
dll gkcodecs MPL-2.0
dll glib-2* LGPL-2.1
dll gmodule-2* LGPL-2.1
dll gobject-2* LGPL-2.1
dll gthread-2* LGPL-2.1
dll iconv* LGPL-2.1
dll icu* Unicode-3.0
dll intl* LGPL-2.1
dll k5sprt* MIT
dll krb5* MIT
dll lgpllibs LGPL-2.1
dll libbcg729* GPL-3.0
dll libbrotli* MIT
dll libc++* Apache-2.0 with the LLVM exception
dll libcef* BSD-3-Clause
dll libcrypto* Apache-2.0
dll libcurl* curl (like MIT)
dll libegl* BSD-3-Clause
dll libffi* MIT
dll libgcrypt* LGPL-2.1
dll libglesv2* BSD-3-Clause
dll libgmp* LGPL-3.0 or GPL-2.0
dll libgnutls* LGPL-2.1
dll libgpg-error* LGPL-2.1
dll libharfbuzz* MIT
dll libhipblas* MIT
dll libhogweed* LGPL-3.0 or GPL-2.0
dll libiconv* LGPL-2.1
dll libilbc* BSD-3-Clause
dll libintl* LGPL-2.1
dll libllama* MIT
dll liblzma* 0BSD
dll libmtmd* MIT
dll libnettle* LGPL-3.0 or GPL-2.0
dll libomp* Apache-2.0 with the LLVM exception
dll libopencore-amr* Apache-2.0
dll libp11-kit* BSD-3-Clause
dll libsbc* LGPL-2.1
dll libskiasharp* MIT
dll libspandsp* LGPL-2.1
dll libspeexdsp* BSD-3-Clause
dll libssh* LGPL-2.1
dll libssh2* BSD-3-Clause
dll libssl* Apache-2.0
dll libtasn1* LGPL-2.1
dll libunwind* Apache-2.0 with the LLVM exception
dll libvlc* LGPL-2.1
dll libwinpthread* MIT
dll libxml2* MIT
dll lua* MIT
dll lz4* BSD-2-Clause
dll moz* MPL-2.0
dll msvcp* Microsoft, closed source
dll nghttp* MIT
dll nss3 MPL-2.0
dll nvjitlink* NVIDIA, closed source
dll nvrtc* NVIDIA, closed source
dll onnxruntime* MIT
dll opencv* Apache-2.0
dll opus BSD-3-Clause
dll pcre2* BSD-3-Clause
dll python3* PSF-2.0
dll qcertonlybackend LGPL-3.0 or paid
dll qgif LGPL-3.0 or paid
dll qico LGPL-3.0 or paid
dll qjpeg LGPL-3.0 or paid
dll qmodernwindowsstyle LGPL-3.0 or paid
dll qnetworklistmanager LGPL-3.0 or paid
dll qopensslbackend LGPL-3.0 or paid
dll qschannelbackend LGPL-3.0 or paid
dll qsvg* LGPL-3.0 or paid
dll qt5* LGPL-3.0 or paid
dll qt6* LGPL-3.0 or paid
dll qtuiotouchplugin LGPL-3.0 or paid
dll qwindows LGPL-3.0 or paid
dll rocblas* MIT
dll sdl2* Zlib
dll snappy* BSD-3-Clause
dll softokn3 MPL-2.0
dll sqlite3* public domain
dll swresample* LGPL-2.1 or GPL
dll swscale* LGPL-2.1 or GPL
dll system.* MIT
dll ucrtbase* Microsoft, closed source
dll vccorlib* Microsoft, closed source
dll vcruntime* Microsoft, closed source
dll vk_swiftshader* Apache-2.0
dll vulkan-1* Apache-2.0
dll webview2loader* Microsoft WebView2 SDK licence
dll winsparkle* MIT
dll wx* wxWindows (like LGPL)
dll xul MPL-2.0
dll xxhash* BSD-2-Clause
dll z Zlib
dll zlib* Zlib
dll zstd* BSD-3-Clause
"""

names = {}


def add(kind, name, licence):
    licence = " ".join(str(licence).replace("/", " OR ").split()) if kind == "rust" else str(licence).strip()
    if re.fullmatch(r"[\w@./*+-]{1,100}", name) and 1 < len(licence) < 60 and "SEE" not in licence and "\n" not in licence:
        names.setdefault((kind, name.lower()), licence)


for line in KNOWN.strip().splitlines():
    kind, name, licence = line.split(" ", 2)
    add(kind, name, licence)

home = pathlib.Path.home()
for root in [pathlib.Path("vendor"), *(home / ".cargo/registry/src").glob("*")]:
    for file in root.glob("*/Cargo.toml"):
        try:
            package = tomllib.loads(file.read_text("utf-8"))["package"]
        except (KeyError, ValueError, OSError):
            continue
        if isinstance(package.get("license"), str):
            add("rust", package["name"], package["license"])
NPM = ["app/node_modules", home / "AppData/Roaming/npm/node_modules", "C:/Program Files/nodejs/node_modules"]
for file in (f for root in NPM for f in pathlib.Path(root).rglob("package.json")):
    if file.parts[-3] != "node_modules" and not file.parts[-3].startswith("@"):
        continue
    try:
        package = json.loads(file.read_text("utf-8"))
    except (ValueError, OSError):
        continue
    if isinstance(package.get("license"), str) and isinstance(package.get("name"), str) and not package.get("private"):
        add("npm", package["name"], package["license"])

out = pathlib.Path("crates/core/src/study/licences.txt")
out.write_text("".join(f"{k} {n} {v}\n" for (k, n), v in sorted(names.items())), encoding="utf-8", newline="\n")
print(len(names), "names,", out.stat().st_size, "bytes")
