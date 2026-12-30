r"""Packs copies of Windows programs with the real UPX and checks that Basira reads
the same texts and borrowed functions from the packed copy as from the original.

usage: py scripts\compare_upx.py path\to\upx.exe [how many, 60 if left out]
UPX is a separate program (https://upx.github.io). Nothing that it packs is run."""
import json, os, pathlib, subprocess, sys, tempfile

BASIRA = pathlib.Path(__file__).parent.parent / 'target' / 'release' / 'basira.exe'
WAYS = ['--nrv2b', '--nrv2d', '--nrv2e', '--lzma']


def scan(path):
    out = subprocess.run([BASIRA, 'scan', '--fast', '--json', path], capture_output=True)
    return json.loads(out.stdout)


def functions(report):
    # UPX writes one library name in capitals, and loads some functions its own way.
    return {name.lower() for group in report['structure']['imports']['groups'].values() for name in group}


def texts(report):
    # The signature is outside the program, and UPX leaves it out.
    return {text['text'] for text in report['strings']['items'] if text['kind'] != 'other'
            and not any(s in text['text'] for s in ('microsoft.com/', 'Production PCA')) and text['text'].lower() != 'kernel32.dll'}


def main():
    upx, most = sys.argv[1], int(sys.argv[2]) if len(sys.argv) > 2 else 60
    windows = pathlib.Path(os.environ['WINDIR'])
    names = []
    for folder in ('System32', 'SysWOW64'):
        found = sorted(windows.joinpath(folder).glob('*.exe'))
        fits = [f for f in found if 30_000 < f.stat().st_size < 3_000_000]
        names += fits[:: max(1, 2 * len(fits) // (2 * most))][:most]
    same = different = left = 0
    with tempfile.TemporaryDirectory() as temp:
        for number, source in enumerate(names):
            plain, packed = pathlib.Path(temp, 'plain.exe'), pathlib.Path(temp, 'packed.exe')
            plain.write_bytes(source.read_bytes())
            packed.unlink(missing_ok=True)
            # Windows programs have a setting that UPX refuses without --force.
            way = WAYS[number % 4]
            subprocess.run([upx, '-q', '--force', way, '-o', packed, plain], capture_output=True)
            if not packed.exists():
                left += 1
                continue
            a, b = scan(plain), scan(packed)
            lost = texts(a) - texts(b)
            gone = functions(a) - functions(b)
            extra = functions(b) - functions(a)
            if b['identity'].get('opened') == 'UPX' and not gone and not extra and len(lost) <= len(texts(a)) // 50:
                same += 1
            else:
                different += 1
                print(source, way, b['identity'].get('opened'), 'functions', sorted(gone)[:5], sorted(extra)[:5], 'texts', len(lost), 'of', len(texts(a)), sorted(lost)[:3])
    print(f'{same} the same, {different} different, {left} that UPX did not pack')


main()
