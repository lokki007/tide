"""Reads which parts of Windows a program is linked to, and says no when one of them can go online."""
import struct, sys
NET = {"ws2_32", "wsock32", "winhttp", "wininet", "urlmon", "dnsapi", "iphlpapi", "mswsock", "rasapi32", "webio", "httpapi", "websocket", "netapi32", "mpr"}

def parts(b):
    pe = struct.unpack_from("<I", b, 60)[0]
    n, opt = struct.unpack_from("<H", b, pe + 6)[0], struct.unpack_from("<H", b, pe + 20)[0]
    dirs = pe + 24 + (112 if struct.unpack_from("<H", b, pe + 24)[0] == 0x20B else 96)
    secs = [struct.unpack_from("<IIII", b, pe + 24 + opt + 40 * i + 8) for i in range(n)]
    at = lambda rva: next(rva - v + p for size, v, raw, p in secs if v <= rva < v + max(size, raw))
    text = lambda rva: b[at(rva):b.index(b"\0", at(rva))].decode().lower()
    # Those needed at the start, and those fetched when first used.
    for d, step, name in ((1, 20, 12), (13, 32, 4)):
        rva = struct.unpack_from("<I", b, dirs + 8 * d)[0]
        if not rva: continue
        o = at(rva)
        while (r := struct.unpack_from("<I", b, o + name)[0]):
            yield text(r)
            o += step

b = open(sys.argv[1], "rb").read()
v = sorted(set(parts(b)))
print("\n".join(v))
bad = [d for d in v if d.removesuffix(".dll") in NET or "winsock" in d or "networking" in d]
# Loaded by name while running would show up as text.
bad += [n for n in ("ws2_32.dll", "winhttp.dll", "wininet.dll", "urlmon.dll") if n.encode() in b.lower() or n.encode("utf-16le") in b.lower()]
sys.exit(f"can go online: {bad}" if bad else 0)
