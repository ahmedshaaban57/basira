"""Makes crates/core/src/study/licences.txt: the usual licence of open libraries.

Run it from Basira's folder:  py scripts\\make_licences.py
It reads package lists that are already on this computer (Rust crates and npm
packages with their own licence line) and adds the short list below. Only names
and licence names are kept.
"""
import html
import json
import pathlib
import re
import tomllib

# A name that ends with * stands for everything that starts like that.
KNOWN = """
android androidx.* Apache-2.0
android com.airbnb.android:lottie* Apache-2.0
android com.github.bumptech.glide:* BSD-2-Clause and Apache-2.0
android com.google.accompanist:* Apache-2.0
android com.google.android.gms:* Google's own terms (closed source)
android com.google.android.material:* Apache-2.0
android com.google.code.gson:* Apache-2.0
android com.google.dagger:* Apache-2.0
android com.google.errorprone:* Apache-2.0
android com.google.firebase:* Apache-2.0
android com.google.guava:* Apache-2.0
android com.jakewharton* Apache-2.0
android com.squareup.* Apache-2.0
android io.coil-kt* Apache-2.0
android io.reactivex.* Apache-2.0
android org.jetbrains.kotlin* Apache-2.0
android org.jetbrains:annotations Apache-2.0
python certifi MPL-2.0
python charset_normalizer MIT
python click BSD-3-Clause
python colorama BSD-3-Clause
python flask BSD-3-Clause
python idna BSD-3-Clause
python jinja2 BSD-3-Clause
python lxml BSD-3-Clause
python markdown_it MIT
python numpy BSD-3-Clause
python pandas BSD-3-Clause
python pefile MIT
python pil MIT-CMU
python psutil BSD-3-Clause
python pydantic* MIT
python pygments BSD-2-Clause
python pyqt5 GPL-3.0 or paid
python pyqt6 GPL-3.0 or paid
python pyside6 LGPL-3.0 or paid
python requests Apache-2.0
python rich MIT
python setuptools MIT
python tqdm MPL-2.0 and MIT
python urllib3 MIT
python yaml MIT
python yara Apache-2.0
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
go github.com/aymanbagabas/* MIT
go github.com/aymerick/douceur MIT
go github.com/pierrec/lz4* BSD-3-Clause
go dario.cat/mergo BSD-3-Clause
go github.com/atotto/clipboard BSD-3-Clause
go github.com/clipperhouse/* MIT
go github.com/huandu/xstrings MIT
go github.com/Masterminds/goutils Apache-2.0
go github.com/xo/terminfo MIT
go go.yaml.in/yaml/v3 MIT and Apache-2.0
go go.yaml.in/yaml/v2 Apache-2.0
go github.com/erikgeiser/coninput MIT
go github.com/pelletier/go-toml* MIT
go github.com/go-ole/go-ole MIT
go github.com/golang/groupcache Apache-2.0
go github.com/golang/protobuf BSD-3-Clause
go github.com/golang/snappy BSD-3-Clause
go gopkg.in/ini.v1 Apache-2.0
go github.com/ulikunitz/xz BSD-3-Clause
go github.com/catppuccin/go MIT
go github.com/gabriel-vasile/mimetype MIT
go github.com/kballard/go-shellquote MIT
go github.com/yuin/goldmark-emoji MIT
go github.com/goccy/go-yaml MIT
go github.com/goccy/go-json MIT
go github.com/olekukonko/tablewriter MIT
go github.com/x448/float16 MIT
go filippo.io/edwards25519 BSD-3-Clause
go github.com/alexbrainman/sspi BSD-3-Clause
go github.com/beorn7/perks MIT
go github.com/diskfs/go-diskfs MIT
go github.com/djherbis/times MIT
go github.com/go-json-experiment/json BSD-3-Clause
go github.com/munnerz/goautoneg BSD-3-Clause
go software.sslmate.com/src/go-pkcs12 BSD-3-Clause
go github.com/andybalholm/brotli MIT
go github.com/andybalholm/cascadia BSD-2-Clause
go github.com/fsnotify/fsnotify BSD-3-Clause
go github.com/klauspost/pgzip MIT
go github.com/subosito/gotenv MIT
go cloud.google.com/go* Apache-2.0
go github.com/bits-and-blooms/* BSD-3-Clause
go github.com/davecgh/go-spew ISC
go github.com/pmezard/go-difflib BSD-3-Clause
go github.com/dlclark/regexp2 MIT
go github.com/go-errors/errors MIT
go github.com/go-sql-driver/mysql MPL-2.0
go github.com/lib/pq MIT
go github.com/sergi/go-diff MIT
go github.com/yusufpapurcu/wmi MIT
go github.com/google/jsonschema-go MIT
go github.com/Microsoft/go-winio MIT
go github.com/Microsoft/hcsshim MIT
go github.com/segmentio/* MIT
go github.com/yosida95/uritemplate* BSD-3-Clause
go github.com/russross/blackfriday* BSD-2-Clause
go github.com/bmatcuk/doublestar* MIT
go github.com/tidwall/* MIT
go github.com/json-iterator/go MIT
go github.com/modern-go/* Apache-2.0
go github.com/rs/zerolog MIT
go github.com/hinshun/vt10x MIT
go github.com/creack/pty MIT
go github.com/Azure/go-ntlmssp MIT
go github.com/AlecAivazis/survey* MIT
go github.com/golang-jwt/jwt* MIT
go github.com/google/gopacket BSD-3-Clause
go github.com/google/nftables Apache-2.0
go github.com/google/go-github* BSD-3-Clause
go github.com/google/go-querystring BSD-3-Clause
go github.com/googleapis/* BSD-3-Clause
go github.com/felixge/httpsnoop MIT
go github.com/jmespath/go-jmespath Apache-2.0
go github.com/moby/* Apache-2.0
go github.com/ProtonMail/go-crypto BSD-3-Clause
go github.com/cloudflare/circl BSD-3-Clause and others
go github.com/cyphar/filepath-securejoin BSD-3-Clause and MPL-2.0
go github.com/go-git/* Apache-2.0
go github.com/jbenet/go-context MIT
go github.com/kevinburke/ssh_config MIT
go github.com/emirpasic/gods BSD-2-Clause
go github.com/xanzy/ssh-agent Apache-2.0
go github.com/skeema/knownhosts Apache-2.0
go github.com/pjbgf/sha1cd Apache-2.0
go github.com/urfave/cli* MIT
go github.com/BurntSushi/toml MIT
go go.etcd.io/* MIT or Apache-2.0
net Microsoft.Win32.* MIT
net Microsoft.CSharp MIT
net Microsoft.VisualBasic* MIT
net Microsoft.Bcl.* MIT
net Microsoft.Identity.Client* MIT
net Microsoft.IdentityModel.* MIT
net Microsoft.ApplicationInsights* MIT
net Microsoft.AspNetCore.* MIT
net Microsoft.EntityFrameworkCore* MIT
net Microsoft.IO.RecyclableMemoryStream MIT
net Microsoft.Toolkit.* MIT
net Microsoft.Xaml.Behaviors* MIT
net Microsoft.Graphics.Win2D MIT
net Microsoft.Windows.CsWinRT MIT
net Microsoft.Windows.SDK.* Microsoft Windows SDK licence
net Microsoft.Windows.ApplicationModel.* Microsoft Windows App SDK licence
net Microsoft.Windows.AI.* Microsoft Windows App SDK licence
net Microsoft.Windows.App* Microsoft Windows App SDK licence
net Microsoft.Windows.BadgeNotifications* Microsoft Windows App SDK licence
net Microsoft.Windows.Management.* Microsoft Windows App SDK licence
net Microsoft.Windows.Media.* Microsoft Windows App SDK licence
net Microsoft.Windows.PushNotifications* Microsoft Windows App SDK licence
net Microsoft.Windows.Security.* Microsoft Windows App SDK licence
net Microsoft.Windows.Storage* Microsoft Windows App SDK licence
net Microsoft.Windows.System* Microsoft Windows App SDK licence
net Microsoft.Windows.Widgets* Microsoft Windows App SDK licence
net Microsoft.WindowsAppRuntime* Microsoft Windows App SDK licence
net Microsoft.InteractiveExperiences* Microsoft Windows App SDK licence
net Microsoft.Security.Authentication.OAuth* Microsoft Windows App SDK licence
net Microsoft.Graphics.Imaging* Microsoft Windows App SDK licence
net Microsoft.UI.* Microsoft Windows App SDK licence
net Microsoft.WinUI Microsoft Windows App SDK licence
net Microsoft.WindowsAppSDK* Microsoft Windows App SDK licence
net Microsoft.Web.WebView2* Microsoft WebView2 SDK licence
net Google.Protobuf BSD-3-Clause
net Grpc.* Apache-2.0
net H.NotifyIcon* MIT
net H.GeneratedIcons* MIT
net protobuf-net* Apache-2.0
net SQLitePCLRaw.* Apache-2.0
net WinRT.Runtime MIT
net WindowsBase MIT
net PresentationCore* MIT
net PresentationFramework* MIT
net PresentationUI MIT
net ReachFramework MIT
net UIAutomation* MIT
net WindowsFormsIntegration MIT
net netstandard MIT
net mscorlib MIT
net System MIT
net zxing Apache-2.0
net ZXing.Net* Apache-2.0
net CsvHelper MS-PL or Apache-2.0
net FluentValidation* Apache-2.0
net AutoMapper* MIT
net MediatR* Apache-2.0
net log4net Apache-2.0
net Castle.Core Apache-2.0
net BouncyCastle* MIT
net Azure.* MIT
net MessagePack* MIT
net NAudio* MIT
net SharpDX* MIT
net Vortice.* MIT
net SharpGen.* MIT
net NJsonSchema* MIT
net Namotion.Reflection MIT
net PInvoke.* MIT
net RulesEngine MIT
net FastExpressionCompiler MIT
net LiteDB MIT
net Prism.* MIT
net ReactiveUI* MIT
net HtmlAgilityPack MIT
net AngleSharp* MIT
dll _ctypes PSF-2.0
dll _socket PSF-2.0
dll pyexpat PSF-2.0
dll select PSF-2.0
dll unicodedata PSF-2.0
dll _hashlib PSF-2.0
dll _sqlite3 PSF-2.0
dll _ssl PSF-2.0
dll _asyncio PSF-2.0
dll _bz2 PSF-2.0
dll _decimal PSF-2.0
dll _elementtree PSF-2.0
dll _lzma PSF-2.0
dll _multiprocessing PSF-2.0
dll _overlapped PSF-2.0
dll _queue PSF-2.0
dll _uuid PSF-2.0
dll _wmi PSF-2.0
dll _zoneinfo PSF-2.0
dll winsound PSF-2.0
dll _tkinter PSF-2.0
dll _msi PSF-2.0
dll _curses PSF-2.0
dll _testcapi PSF-2.0
dll clrcompression MIT
dll clretwrc MIT
dll clrgc* MIT
dll clrjit* MIT
dll hostfxr MIT
dll hostpolicy MIT
dll mscordaccore* MIT
dll mscordbi MIT
dll mscorrc* MIT
dll msquic* MIT
dll wpfgfx_cor3 MIT
dll penimc_cor3 MIT
dll presentationnative_cor3 MIT
dll msalruntime* Microsoft, closed source
dll dbghelp Microsoft, closed source
dll xinput1_* Microsoft, closed source
dll xaudio2_* Microsoft, closed source
dll winpty* MIT
dll libexpat* MIT
dll libzstd* BSD-3-Clause
dll liblz4* BSD-2-Clause
dll libbz2* bzip2 (like BSD)
dll libcares* MIT
dll libgcc_s* GPL-3.0 with the GCC runtime exception
dll libstdc++* GPL-3.0 with the GCC runtime exception
dll libidn2* LGPL-3.0 or GPL-2.0
dll libunistring* LGPL-3.0 or GPL-2.0
dll libpcre2* BSD-3-Clause
dll libpsl* MIT
dll libasprintf* LGPL-2.1
dll libeay32 OpenSSL (like BSD)
dll ssleay32 OpenSSL (like BSD)
dll tcl86* Tcl/Tk (like BSD)
dll tk86* Tcl/Tk (like BSD)
dll qicns LGPL-3.0 or paid
dll qtga LGPL-3.0 or paid
dll qtiff LGPL-3.0 or paid
dll qwbmp LGPL-3.0 or paid
dll qwebp LGPL-3.0 or paid
dll qpdf LGPL-3.0 or paid
dll qsqlite LGPL-3.0 or paid
dll qoffscreen LGPL-3.0 or paid
dll qminimal LGPL-3.0 or paid
dll qdirect2d LGPL-3.0 or paid
dll qwindowsvistastyle LGPL-3.0 or paid
dll clearkey MPL-2.0
dll eossdk* Epic, closed source
rust gix MIT OR Apache-2.0
rust gix-* MIT OR Apache-2.0
rust aws-lc-rs MIT OR Apache-2.0
rust image-webp MIT OR Apache-2.0
rust bitstream-io MIT OR Apache-2.0
rust bytesize MIT OR Apache-2.0
rust clap_complete* MIT OR Apache-2.0
rust crc* MIT OR Apache-2.0
rust encoding_rs_io MIT OR Apache-2.0
rust hyper-timeout MIT OR Apache-2.0
rust unicode-normalization MIT OR Apache-2.0
rust unicode-properties MIT OR Apache-2.0
rust unicode-bidi-mirroring MIT OR Apache-2.0
rust unicode-truncate MIT OR Apache-2.0
rust utf-8 MIT OR Apache-2.0
rust httpdate MIT OR Apache-2.0
rust accesskit* MIT OR Apache-2.0
rust chrono-tz MIT OR Apache-2.0
rust arcstr MIT OR Apache-2.0
rust async-std MIT OR Apache-2.0
rust async-tar MIT OR Apache-2.0
rust async-global-executor MIT OR Apache-2.0
rust bcrypt-pbkdf MIT OR Apache-2.0
rust blowfish MIT OR Apache-2.0
rust keccak MIT OR Apache-2.0
rust p521 MIT OR Apache-2.0
rust bzip2-sys MIT OR Apache-2.0
rust chunked_transfer MIT OR Apache-2.0
rust tiny_http MIT OR Apache-2.0
rust cookie_store MIT OR Apache-2.0
rust email_address MIT OR Apache-2.0
rust fs-err MIT OR Apache-2.0
rust git2 MIT OR Apache-2.0
rust libgit2-sys MIT OR Apache-2.0
rust guillotiere MIT OR Apache-2.0
rust heck MIT OR Apache-2.0
rust http-serde MIT OR Apache-2.0
rust i18n-embed MIT OR Apache-2.0
rust ipc-channel MIT OR Apache-2.0
rust jpeg-decoder MIT OR Apache-2.0
rust keyring MIT OR Apache-2.0
rust keyring-core MIT OR Apache-2.0
rust lazycell MIT OR Apache-2.0
rust fluent-* MIT OR Apache-2.0
rust intl-memoizer MIT OR Apache-2.0
rust intl_pluralrules MIT OR Apache-2.0
rust num-format MIT OR Apache-2.0
rust oauth2 MIT OR Apache-2.0
rust pest MIT OR Apache-2.0
rust pest_* MIT OR Apache-2.0
rust rand_* MIT OR Apache-2.0
rust serde_yaml MIT OR Apache-2.0
rust tagptr MIT OR Apache-2.0
rust yaml-rust2 MIT OR Apache-2.0
rust yasna MIT OR Apache-2.0
rust rcgen MIT OR Apache-2.0
rust minidumper MIT OR Apache-2.0
rust os_str_bytes MIT OR Apache-2.0
rust linkify MIT OR Apache-2.0
rust kasuari MIT OR Apache-2.0
rust color-eyre MIT OR Apache-2.0
rust color-spantrace MIT OR Apache-2.0
rust gpu-alloc MIT OR Apache-2.0
rust gpu-descriptor MIT OR Apache-2.0
rust atoi MIT OR Apache-2.0
rust ed25519 MIT OR Apache-2.0
rust ml-kem MIT OR Apache-2.0
rust flexi_logger MIT OR Apache-2.0
rust crossterm MIT
rust crossterm_winapi MIT
rust dotenvy MIT
rust axum MIT
rust axum-core MIT
rust tokio-stream MIT
rust async-stream MIT
rust hyper-tls MIT
rust tokio-native-tls MIT
rust dashmap MIT
rust colored MIT
rust ratatui-* MIT
rust cached MIT
rust clatter MIT
rust handlebars MIT
rust pem MIT
rust indicatif MIT
rust rustybuzz MIT
rust smawk MIT
rust lopdf MIT
rust portable-pty MIT
rust junction MIT
rust onig MIT
rust curl MIT
rust jsonwebtoken MIT
rust unsafe-libyaml MIT
rust jsonschema* MIT
rust referencing MIT
rust mio-named-pipes MIT
rust radix_trie MIT
rust ordered-multimap MIT
rust fern MIT
rust headers MIT
rust bincode MIT
rust aws-config Apache-2.0
rust aws-credential-types Apache-2.0
rust aws-runtime Apache-2.0
rust aws-sdk-* Apache-2.0
rust aws-sigv4 Apache-2.0
rust aws-smithy-* Apache-2.0
rust aws-types Apache-2.0
rust opentelemetry Apache-2.0
rust opentelemetry-* Apache-2.0
rust winit Apache-2.0
rust flatbuffers Apache-2.0
rust prost Apache-2.0
rust prost-* Apache-2.0
rust codespan-reporting Apache-2.0
rust ed25519-dalek BSD-3-Clause
rust blake3 CC0-1.0 OR Apache-2.0
rust notify CC0-1.0
rust libbz2-rs-sys bzip2 (like BSD)
rust zune-* MIT OR Apache-2.0 OR Zlib
rust av-scenechange MIT
rust v_frame BSD-2-Clause
go github.com/alecthomas/* MIT
go github.com/agnivade/levenshtein MIT
go github.com/asaskevich/govalidator MIT
go github.com/avast/retry-go MIT
go github.com/araddon/dateparse MIT
go github.com/benbjohnson/immutable MIT
go github.com/buger/jsonparser MIT
go github.com/clbanning/mxj MIT
go github.com/danieljoos/wincred MIT
go github.com/fxamacker/cbor* MIT
go github.com/gin-contrib/* MIT
go github.com/go-chi/chi* MIT
go github.com/go-playground/* MIT
go github.com/gobwas/glob MIT
go github.com/itchyny/* MIT
go github.com/jedib0t/go-pretty* MIT
go github.com/jellydator/ttlcache* MIT
go github.com/klauspost/cpuid* MIT
go github.com/leodido/go-urn MIT
go github.com/mailru/easyjson MIT
go github.com/makenowjust/heredoc MIT
go github.com/mgutz/ansi MIT
go github.com/mholt/archives MIT
go github.com/mohae/deepcopy MIT
go github.com/package-url/packageurl-go MIT
go github.com/quic-go/* MIT
go github.com/philhofer/fwd MIT
go github.com/tinylib/msgp MIT
go github.com/rs/xid MIT
go github.com/sahilm/fuzzy MIT
go github.com/sagikazarmark/* MIT
go github.com/skip2/go-qrcode MIT
go github.com/sourcegraph/conc MIT
go github.com/stretchr/objx MIT
go github.com/ugorji/go/codec MIT
go github.com/valyala/fastjson MIT
go github.com/vincent-petithory/dataurl MIT
go github.com/zalando/go-keyring MIT
go github.com/robertkrimen/otto MIT
go github.com/lestrrat-go/strftime MIT
go github.com/microsoft/dev-tunnels MIT
go github.com/microsoft/wmi MIT
go github.com/sebdah/goldie* MIT
go gopkg.in/gomail.v2 MIT
go gopkg.in/knetic/govaluate.v3 MIT
go github.com/git-lfs/gitobj* MIT
go github.com/git-lfs/pktline MIT
go github.com/git-lfs/wildmatch* MIT
go github.com/rubyist/tracerx MIT
go github.com/wasilibs/* MIT
go github.com/peterbourgon/diskv MIT
go github.com/gorilla/css BSD-3-Clause
go go.starlark.net BSD-3-Clause
go github.com/edsrzf/mmap-go BSD-3-Clause
go github.com/imdario/mergo BSD-3-Clause
go github.com/puerkitobio/goquery BSD-3-Clause
go github.com/xhit/go-str2duration* BSD-3-Clause
go github.com/shirou/gopsutil* BSD-3-Clause
go github.com/microsoft/go-mssqldb BSD-3-Clause
go github.com/evanphx/json-patch* BSD-3-Clause
go github.com/dsnet/compress BSD-3-Clause
go github.com/kr/fs BSD-3-Clause
go github.com/remyoudompheng/bigfft BSD-3-Clause
go github.com/srwiley/oksvg BSD-3-Clause
go github.com/srwiley/rasterx BSD-3-Clause
go github.com/insomniacslk/dhcp BSD-3-Clause
go github.com/planetscale/vtprotobuf BSD-3-Clause
go filippo.io/csrf BSD-3-Clause
go go.lsp.dev/* BSD-3-Clause
go github.com/pkg/sftp BSD-2-Clause
go github.com/pkg/browser BSD-2-Clause
go github.com/pkg/xattr BSD-2-Clause
go github.com/magiconair/properties BSD-2-Clause
go github.com/nwaples/rardecode* BSD-2-Clause
go github.com/beevik/etree BSD-2-Clause
go github.com/rabbitmq/amqp091-go BSD-2-Clause
go gopkg.in/warnings.v0 BSD-2-Clause
go github.com/huin/goupnp BSD-2-Clause
go github.com/blevesearch/* Apache-2.0
go github.com/coreos/go-oidc* Apache-2.0
go github.com/go-jose/go-jose* Apache-2.0
go github.com/jonboulle/clockwork Apache-2.0
go github.com/minio/* Apache-2.0
go github.com/oklog/ulid* Apache-2.0
go github.com/opentracing/opentracing-go Apache-2.0
go github.com/roaringbitmap/roaring* Apache-2.0
go github.com/tetratelabs/wazero Apache-2.0
go github.com/theupdateframework/go-tuf* Apache-2.0
go github.com/tink-crypto/* Apache-2.0
go github.com/transparency-dev/* Apache-2.0
go github.com/xeipuuv/* Apache-2.0
go github.com/compose-spec/compose-go* Apache-2.0
go github.com/containers/gvisor-tap-vsock Apache-2.0
go github.com/cyclonedx/cyclonedx-go Apache-2.0
go github.com/google/osv-scalibr Apache-2.0
go github.com/google/rpmpack Apache-2.0
go github.com/google/go-tpm* Apache-2.0
go github.com/peterbourgon/ff* Apache-2.0
go github.com/pires/go-proxyproto Apache-2.0
go github.com/russellhaering/goxmldsig Apache-2.0
go github.com/santhosh-tekuri/jsonschema* Apache-2.0
go github.com/twitchtv/twirp Apache-2.0
go github.com/wk8/go-ordered-map* Apache-2.0
go github.com/elastic/* Apache-2.0
go deps.dev/* Apache-2.0
go github.com/inetaf/tcpproxy Apache-2.0
npm @emotion/* MIT
npm @mui/* MIT
npm @effect/* MIT
npm effect MIT
npm @tootallnate/* MIT
npm classnames MIT
npm codemirror MIT
npm date-fns MIT
npm date-now MIT
npm dnd-core MIT
npm react-dnd* MIT
npm react-draggable MIT
npm react-dropzone MIT
npm react-select MIT
npm react-virtualized-auto-sizer MIT
npm style-to-object MIT
npm inline-style-parser MIT
npm html-react-parser MIT
npm luaparse MIT
npm event-target-shim MIT
npm process MIT
npm proper-lockfile MIT
npm assert MIT
npm console-browserify MIT
npm zustand MIT
npm yjs MIT
npm notistack MIT
npm uplot MIT
npm sql-formatter MIT
npm decimal.js-light MIT
npm darkreader MIT
npm react-frame-component MIT
npm react-resize-detector MIT
npm react-rnd MIT
npm chartjs-plugin-zoom MIT
npm hotkeys-js MIT
npm onnxruntime-web MIT
npm ssh-config MIT
npm use-resize-observer MIT
npm @simonwep/pickr MIT
npm @vue/* MIT
npm wkx MIT
npm request Apache-2.0
npm @fluent/* Apache-2.0
npm @react-spectrum/* Apache-2.0
npm cached-iterable Apache-2.0
npm ssf Apache-2.0
npm typescript-language-server Apache-2.0
npm leaflet BSD-2-Clause
npm extract-zip BSD-2-Clause
npm @sentry/* MIT
java aalto-xml Apache-2.0
java annotations Apache-2.0
java assertj-core Apache-2.0
java auto-common Apache-2.0
java batik-* Apache-2.0
java cglib* Apache-2.0
java cli-parser Apache-2.0
java commons-* Apache-2.0
java error_prone_annotations Apache-2.0
java failureaccess Apache-2.0
java flatbuffers-java Apache-2.0
java google-api-* Apache-2.0
java google-auth-library-* Apache-2.0
java google-http-client* Apache-2.0
java google-oauth-client* Apache-2.0
java gson Apache-2.0
java guava Apache-2.0
java httpclient* Apache-2.0
java httpcore* Apache-2.0
java httpmime Apache-2.0
java imgscalr-lib Apache-2.0
java ini4j Apache-2.0
java j2objc-annotations Apache-2.0
java jackson-* Apache-2.0
java javapoet Apache-2.0
java jsr305 Apache-2.0
java jvm-native-trusted-roots Apache-2.0
java json-smart Apache-2.0
java kotlin-* Apache-2.0
java kotlinx-* Apache-2.0
java listenablefuture Apache-2.0
java log4j-* Apache-2.0
java log4j Apache-2.0
java maven-* Apache-2.0
java netty-* Apache-2.0
java okhttp* Apache-2.0
java okio* Apache-2.0
java plexus-* Apache-2.0
java snakeyaml* Apache-2.0
java wagon-* Apache-2.0
java velocity-engine-core Apache-2.0
java caffeine* Apache-2.0
java fastutil* Apache-2.0
java jna* Apache-2.0
java javacpp* Apache-2.0
java sizeof Apache-2.0
java streamex Apache-2.0
java proto-google-* Apache-2.0
java lz4-java Apache-2.0
java animal-sniffer-annotations MIT
java slf4j-* MIT
java jcl-over-slf4j MIT
java jsoup MIT
java java-websocket MIT
java classgraph MIT
java dd-plist MIT
java checker-qual MIT
java kryo* BSD-3-Clause
java minlog BSD-3-Clause
java reflectasm BSD-3-Clause
java antlr4-runtime BSD-3-Clause
java protobuf-java* BSD-3-Clause
java protobuf-kotlin BSD-3-Clause
java jzlib BSD-3-Clause
java asm BSD-3-Clause
java asm-* BSD-3-Clause
java jaxb-runtime BSD-3-Clause
java txw2 BSD-3-Clause
java istack-commons-runtime BSD-3-Clause
java jakarta.activation BSD-3-Clause
java xstream* BSD-3-Clause
java org.eclipse.jgit* BSD-3-Clause
java commonmark* BSD-2-Clause
java stax2-api BSD-2-Clause
java autolink MIT
java automaton BSD-2-Clause
java javaewah Apache-2.0
java jaxen BSD-3-Clause
java eddsa CC0-1.0
java vavr* Apache-2.0
java juniversalchardet MPL-1.1
java hdrhistogram CC0-1.0 or BSD-2-Clause
java miglayout-* BSD-3-Clause
java jetty* EPL-2.0 or Apache-2.0
java org.eclipse.elk.* EPL-2.0
java org.eclipse.xtext.* EPL-2.0
java dbus-java-* MIT
java java-diff-utils Apache-2.0
java swingx-core LGPL-2.1
java javax.servlet-api CDDL-1.1 or GPL-2.0 with the Classpath exception
net Microsoft.Diagnostics.Tracing.TraceEvent MIT
net Microsoft.FASTER.Core MIT
net Microsoft.Windows.CsWin32 MIT
net Microsoft.Windows.CppWinRT MIT
net SharpZipLib MIT
net TimeZoneConverter MIT
net Validation MIT
net WinUIEx MIT
net ShimSkiaSharp MIT
net Svg.Controls.* MIT
net Svg.Custom MIT
net Svg.Model MIT
net Svg.SceneGraph MIT
net Svg.Animation MIT
net ProDataGrid* MIT
net ILCompiler.Reflection.* MIT
net Onigwrap MIT
net System MIT
net libphonenumber-csharp Apache-2.0
net PhoneNumbers Apache-2.0
dll qmldbg_* LGPL-3.0 or paid
dll qmlfolderlistmodelplugin LGPL-3.0 or paid
dll qmlshapesplugin LGPL-3.0 or paid
dll qquicklayoutsplugin LGPL-3.0 or paid
dll qtgraphicaleffects* LGPL-3.0 or paid
dll qtquick* LGPL-3.0 or paid
dll qtvirtualkeyboard* LGPL-3.0 or paid
dll workerscriptplugin LGPL-3.0 or paid
dll declarative_webchannel LGPL-3.0 or paid
dll msdia140* Microsoft, closed source
dll dbgcore Microsoft, closed source
dll dbgeng Microsoft, closed source
dll directml* Microsoft, closed source
dll coremessagingxp Microsoft, closed source
dll microsoft.gaming.xboxgamebar Microsoft, closed source
dll microsoft.internal.frameworkudk Microsoft, closed source
dll microsoft.inputstatemanager Microsoft, closed source
dll microsoft.apps.stubs* Microsoft, closed source
dll msal-node-runtime Microsoft, closed source
dll oneocr Microsoft, closed source
dll boost_* BSL-1.0
dll microsoft.graphics.canvas* MIT
dll sqlite.interop public domain
dll padlock Apache-2.0 (part of OpenSSL)
dll capi Apache-2.0 (part of OpenSSL)
dll loader_attic Apache-2.0 (part of OpenSSL)
dll legacy Apache-2.0 (part of OpenSSL)
dll avdevice* LGPL-2.1 or GPL
dll avfilter* LGPL-2.1 or GPL
dll steam_api* Valve, closed source
dll discord-rpc* MIT
dll better_sqlite3 MIT
dll _imaging* MIT-CMU
dll _cffi_backend MIT
dll _bcrypt Apache-2.0
dll _psutil_windows BSD-3-Clause
dll tclreg* Tcl/Tk (like BSD)
"""

names = {}
other = set()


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

# Two apps on this computer publish the full list of what they use. Only the
# names and the names of the licences are read.
LOCAL = home / "AppData/Local"
for file in LOCAL.glob("Programs/Microsoft VS Code/*/resources/app/**/ThirdPartyNotices.txt"):
    for line in re.findall(r"(?m)^([@\w./-]+) v?\d[^ \n]* - ([\w .()+-]{2,50})$", file.read_text("utf-8", "replace")):
        add("npm", *line)
PLAIN = {
    "Apache License 2.0": "Apache-2.0", "MIT License": "MIT", "ISC License": "ISC", "zlib License": "Zlib",
    "Mozilla Public License 2.0": "MPL-2.0", "BSD Zero Clause License": "0BSD",
    'BSD 3-Clause "New" or "Revised" License': "BSD-3-Clause", 'BSD 2-Clause "Simplified" License': "BSD-2-Clause",
    "Boost Software License 1.0": "BSL-1.0", "Creative Commons Zero v1.0 Universal": "CC0-1.0",
    "Unicode License v3": "Unicode-3.0", "The Unlicense": "Unlicense",
}
for file in LOCAL.glob("Discord/*/ThirdPartyNotices.html"):
    for part in file.read_text("utf-8", "replace").split("<h2>")[1:]:
        title = html.unescape(part.split("<", 1)[0]).strip()
        for name in re.findall(r"crates\.io/crates/([\w-]+)/", part.split("<pre>")[0]):
            if title in PLAIN:
                add("rust", name, PLAIN[title])
            else:
                other.add(title)
print("Licence titles without a short name:", sorted(other))

out = pathlib.Path("crates/core/src/study/licences.txt")
out.write_text("".join(f"{k} {n} {v}\n" for (k, n), v in sorted(names.items())), encoding="utf-8", newline="\n")
print(len(names), "names,", out.stat().st_size, "bytes")
