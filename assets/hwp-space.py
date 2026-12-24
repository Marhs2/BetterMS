"""ui/hwp.ttf 만들기: 한글(HWP)의 줄 규칙을 담은, 빈칸만 있는 글꼴.

한글은 글꼴이 무엇이든 빈칸을 글자 크기의 절반으로, 줄의 밑선을 글자 크기의 85% 자리로 잡는다.
CSS로는 정할 수 없는 값이라 맨 앞 글꼴로 넣어 맞춘다. 다른 글자는 다음 글꼴로 넘어간다.
"""
from struct import pack

EM, UP, DOWN = 1000, 850, 150
name = ''.join(['BetterMS HWP Space']).encode('utf-16-be')
tables = {
    b'OS/2': pack('>HhHHHhhhhhhhhhhh10s4L4sHHHhhhHHLLhhHHH', 4, 500, 400, 5, 0, 650, 600, 0, 75, 650, 600, 0, 350, 50, 260, 0, b'\0' * 10, 1, 0, 0, 0, b'BtMS', 64, 32, 160, UP, -DOWN, 0, UP, DOWN, 1, 0, 500, 700, 0, 32, 1),
    b'cmap': pack('>HHHHL', 0, 1, 3, 1, 12) + pack('>HHHHHHH3HH3H3h3H', 4, 40, 0, 6, 4, 1, 2, 32, 160, 0xffff, 0, 32, 160, 0xffff, 1 - 32, 1 - 160, 1, 0, 0, 0),
    b'glyf': b'\0\0\0\0',
    b'head': pack('>LLLLHHqqhhhhHHhhh', 0x10000, 0x10000, 0, 0x5F0F3CF5, 3, EM, 0, 0, 0, 0, 0, 0, 0, 8, 2, 0, 0),
    b'hhea': pack('>LhhhHhhhhhh8xhH', 0x10000, UP, -DOWN, 0, 500, 0, 0, 0, 1, 0, 0, 0, 2),
    b'hmtx': pack('>HhHh', 500, 0, 500, 0),
    b'loca': pack('>HHH', 0, 0, 0),
    b'maxp': pack('>LHHHHHHHHHHHHHH', 0x10000, 2, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0),
    b'name': pack('>HHH', 0, 4, 54) + b''.join(pack('>HHHHHH', 3, 1, 0x409, i, len(name), 0) for i in (1, 3, 4, 6)) + name,
    b'post': pack('>LLhhLLLLL', 0x30000, 0, -110, 50, 0, 0, 0, 0, 0),
}
total = lambda b: sum(int.from_bytes(b[i:i + 4].ljust(4, b'\0'), 'big') for i in range(0, len(b), 4)) & 0xffffffff
at, head, body = 12 + 16 * len(tables), b'', b''
for tag, data in sorted(tables.items()):
    head += tag + pack('>LLL', total(data), at + len(body), len(data))
    body += data.ljust(-len(data) % 4 + len(data), b'\0')
font = pack('>LHHHH', 0x10000, len(tables), 128, 3, len(tables) * 16 - 128) + head + body
where = font.index(tables[b'head']) + 8
font = font[:where] + pack('>L', (0xB1B0AFBA - total(font)) & 0xffffffff) + font[where + 4:]
open('ui/hwp.ttf', 'wb').write(font)
