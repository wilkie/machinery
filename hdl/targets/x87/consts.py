#!/usr/bin/env python3
"""The constants of `fp80_trans.machine`, to 126 fractional bits:

    python3 -I targets/x87/consts.py > targets/x87/fp80_consts.machine

Worked out with exact rational arithmetic (series summed until the terms
are below 2^-200), then truncated."""
from fractions import Fraction as F

BITS = 126

def atan(x, terms=400):
    # (For |x| <= 1: the series in x/(1+sqrt(1+x^2)) halved twice would be
    # quicker; Euler's series converges for all of these well enough.)
    x = F(x); y = x * x / (1 + x * x); s = F(0); t = x / (1 + x * x)
    for n in range(terms):
        s += t
        t *= y * F(2 * n + 2, 2 * n + 3)
        if t < F(1, 1 << 220): break
    return s

def ln(x):
    # ln x = 2 atanh((x-1)/(x+1)).
    x = F(x); s = (x - 1) / (x + 1); s2 = s * s; acc = F(0); t = s; n = 1
    while abs(t) > F(1, 1 << 230):
        acc += t / n; t *= s2; n += 2
    return 2 * acc

LN2 = ln(2)

def exp(x):
    x = F(x); acc = F(1); t = F(1); n = 1
    while abs(t) > F(1, 1 << 230):
        t *= x / n; acc += t; n += 1
    return acc

def q(x):
    """x >= 0 as a Q2.126 literal."""
    v = int(F(x) * (1 << BITS))
    assert 0 <= v < (1 << 128), x
    return '0x%032X' % v

def table(name, doc, values):
    n = len(values)
    out = ['/// ' + doc, 'unit %s(i: u8) -> u128 {' % name, '    let t: [u128; %d] = [' % n]
    out += ['        %s,' % q(v) for v in values]
    out += ['    ];', '    return t[i];', '}', '']
    return '\n'.join(out)

print('''// Constants for `fp80_trans.machine`, in Q2.126 (a u128 whose bit 126 is
// one). By `consts.py`. Do not edit.
''')
print(table('TransRecip', '1/(n+1) for n = 0 to 63.', [F(1, n + 1) for n in range(64)]))
print(table('TransAtan', 'atan(i/8) for i = 0 to 8.', [atan(F(i, 8)) for i in range(9)]))
print(table('TransLog2', 'log2(j/16) + 1 for j = 12 to 24 (the one added to keep it positive).', [ln(F(j, 16)) / LN2 + 1 for j in range(12, 25)]))
print(table('TransExp2', '2^(k/16) for k = -16 to 16.', [exp(F(k, 16) * LN2) for k in range(-16, 17)]))
print('/// ln 2.\nunit TransLn2() -> u128 { return %s; }\n' % q(LN2))
print('/// 1/ln 2, halved (it is above 1).\nunit TransInvLn2Half() -> u128 { return %s; }\n' % q(1 / LN2 / 2))
