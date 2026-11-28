#!/usr/bin/env python3
"""targets/i486/timing.machine from the 386's table's entries (for their
names) and the 486's clock counts.

    python3 -I research/i486/table.py > targets/i486/timing.machine

The counts are the i486 column of the public "80x86 Integer Instruction Set
(8088 - Pentium)" list (Intel's manuals' figures), typed in below by
instruction; where the list gives a range the comment beside the entry says
what was made of it. No trace of a 486 was at hand to fit (SPEC 11.2b says
a table is meant to be measured: this one is not)."""
import re, sys, os

here = os.path.dirname(os.path.abspath(__file__))
src = open(os.path.join(here, '../../targets/i386/timing.machine')).read()
keys = re.findall(r'^    ([A-Z][A-Za-z0-9_]*(?:<\d+>)?) =>', src, re.M)

IDX = lambda x: f'({x}.ea & 1)'                       # an index register: a clock
BOTH = lambda x: f'(({x}.ea & 1) + ({x}.ea >> 1))'    # and a displacement with an immediate: another
def rm(x, mem, reg, pen=IDX):
    return f'if {x}.is_mem {{ {mem} + {pen(x)} }} else {{ {reg} }}'
def rep(one, first, more, zero):
    return f'if !repeating() {{ {one} }} else if restarted() {{ {more} }} else if count_zero() {{ {zero} }} else {{ {first} }}'
def width(k):
    m = re.search(r'<(\d+)>', k)
    return int(m.group(1)) if m else 8

def entry(k):
    b = re.sub(r'<\d+>', '', k); w = width(k)
    cmp_ = lambda x, pen=IDX: f'if {x}.is_mem {{ (if op == AluOp::Cmp {{ 2 }} else {{ 3 }}) + {pen(x)} }} else {{ 1 }}'
    T = {
        'Aaa': '3', 'Aad': '14', 'Aam': '15', 'Aas': '3', 'Daa': '2', 'Das': '2',
        'Alu_al_imm8': '1', 'Alu_ax_imm': '1',
        'Alu_r8_rm8': rm('src', 2, 1), 'Alu_r_rm': rm('src', 2, 1),
        'Alu_rm8_r8': cmp_('dst'), 'Alu_rm_r': cmp_('dst'),
        'Alu_rm8_imm8': cmp_('dst', BOTH), 'Alu_rm_imm': cmp_('dst', BOTH), 'Alu_rm_simm8': cmp_('dst', BOTH),
        'Bound': '7',
        # (6 to 42 and 6 to 103 by where the bit is: a clock and three a place.)
        'Bsf': f'(if src == 0 {{ 6 }} else {{ 8 + trailing_zeros<{w}>(src) }}) + (if src.is_mem {{ 1 }} else {{ 0 }})',
        'Bsr': f'if src == 0 {{ 6 }} else {{ 7 + 3 * leading_zeros<{w}>(src) }}',
        'Bt_rm_imm': 'if dst.is_mem { (if op == 4 { 3 } else { 8 }) } else { (if op == 4 { 3 } else { 6 }) }',
        'Bt_rm_r': 'if dst.is_mem { (if op == BitOp::Test { 8 } else { 13 }) } else { (if op == BitOp::Test { 3 } else { 6 }) }',
        'Call_rel': '3', 'Call_rm': '5', 'Call_far': '18', 'Call_far_mem': '17',
        'Jmp_rel8': '3', 'Jmp_rel': '3', 'Jmp_rm': '5', 'Jmp_far': '17', 'Jmp_far_mem': '13',
        'Cbw': '3', 'Cwd': '3', 'Clc': '2', 'Cld': '2', 'Cli': '5', 'Clts': '7', 'Cmc': '2', 'Stc': '2', 'Std': '2', 'Sti': '5',
        # (A repeated string instruction: 5 with no count, else a start and so much an element.)
        'Cmps': rep(8, 14, 7, 5), 'Cmpsb': rep(8, 14, 7, 5),
        'Movs': rep(7, 15, 3, 5), 'Movsb': rep(7, 15, 3, 5),
        'Stos': rep(5, 11, 4, 5), 'Stosb': rep(5, 11, 4, 5),
        'Lods': rep(5, 11, 4, 5), 'Lodsb': rep(5, 11, 4, 5),
        'Scas': rep(6, 12, 5, 5), 'Scasb': rep(6, 12, 5, 5),
        # (I/O: the list's count less the two clocks of its bus cycle, which the bus charges.)
        'Ins': rep(15, 22, 6, 15), 'Insb': rep(15, 22, 6, 15),
        'Outs': rep(15, 20, 3, 15), 'Outsb': rep(15, 20, 3, 15),
        'In_al_dx': '12', 'In_al_imm8': '12', 'In_ax_dx': '12', 'In_ax_imm8': '12',
        'Out_dx_al': '14', 'Out_dx_ax': '14', 'Out_imm8_al': '14', 'Out_imm8_ax': '14',
        'Dec_r': '1', 'Inc_r': '1', 'Dec_rm8': rm('dst', 3, 1), 'Dec_rm': rm('dst', 3, 1), 'Inc_rm8': rm('dst', 3, 1), 'Inc_rm': rm('dst', 3, 1),
        'Div_rm8': '16', 'Div_rm': {16: '24', 32: '40'}.get(w, '16'),
        'Idiv_rm8': rm('src', 20, 19), 'Idiv_rm': rm('src', {16: 28, 32: 44}.get(w, 20), {16: 27, 32: 43}.get(w, 19)),
        'Enter': 'if (level & 0x1F) == 0 { 14 } else if (level & 0x1F) == 1 { 17 } else { 17 + 3 * ((level & 0x1F) as u32) }',
        'Leave': '5', 'Hlt': '4',
        # (13 to 18, 26 or 42 by the multiplier's significant bits, as the 386's early out.)
        'Imul_r_rm': f'10 + mul_bits<{w}>(src, true)', 'Imul_r_rm_imm': f'10 + mul_bits<{w}>(k, true)', 'Imul_r_rm_simm8': f'10 + mul_bits<{w}>(k, true)',
        'Imul_rm8': '10 + mul_bits<8>(src, true)', 'Imul_rm': f'10 + mul_bits<{w}>(src, true)',
        'Mul_rm8': '10 + mul_bits<8>(src, false)', 'Mul_rm': f'10 + mul_bits<{w}>(src, false)',
        'Int3': '26', 'Int_imm8': '30', 'Into': 'if OF == 1 { 28 } else { 3 }', 'Iret': '15',
        'Jcc': 'if condition(c) { 3 } else { 1 }', 'Jcc_near': 'if condition(c) { 3 } else { 1 }',
        'Jcxz': 'if count_zero() { 8 } else { 5 }',
        'Loop': 'if count_last() { 6 } else { 7 }',
        'Loope': 'if count_last() || ZF == 0 { 6 } else { 9 }', 'Loopne': 'if count_last() || ZF == 1 { 6 } else { 9 }',
        'Lahf': '3', 'Sahf': '2',
        'Lds': '6', 'Les': '6', 'Lfs': '6', 'Lgs': '6', 'Lss': '6',
        'Lea': f'1 + {IDX("src")}',
        'Mov_al_moffs': '1', 'Mov_ax_moffs': '1', 'Mov_moffs_al': '1', 'Mov_moffs_ax': '1',
        'Mov_r8_imm8': '1', 'Mov_r_imm': '1',
        'Mov_r8_rm8': rm('src', 1, 1), 'Mov_r_rm': rm('src', 1, 1),
        'Mov_rm8_r8': rm('dst', 1, 1), 'Mov_rm_r': rm('dst', 1, 1),
        'Mov_rm8_imm8': rm('dst', 1, 1, BOTH), 'Mov_rm_imm': rm('dst', 1, 1, BOTH),
        'Mov_rm_sreg': '3', 'Mov_sreg_rm': 'if protected() { 9 } else { 3 }',
        'Movsx_r_rm16': '3', 'Movsx_r_rm8': '3', 'Movzx_r_rm16': '3', 'Movzx_r_rm8': '3',
        'Neg_rm8': rm('dst', 3, 1), 'Neg_rm': rm('dst', 3, 1), 'Not_rm8': rm('dst', 3, 1), 'Not_rm': rm('dst', 3, 1),
        'Pop_ds': 'if protected() { 9 } else { 3 }', 'Pop_es': 'if protected() { 9 } else { 3 }', 'Pop_fs': 'if protected() { 9 } else { 3 }',
        'Pop_gs': 'if protected() { 9 } else { 3 }', 'Pop_ss': 'if protected() { 9 } else { 3 }',
        'Pop_r': '1', 'Pop_rm': rm('dst', 6, 1), 'Popa': '9', 'Popf': 'if protected() { 6 } else { 9 }',
        'Push_cs': '3', 'Push_ds': '3', 'Push_es': '3', 'Push_fs': '3', 'Push_gs': '3', 'Push_ss': '3',
        'Push_imm': '1', 'Push_simm8': '1', 'Push_r': '1', 'Push_rm': rm('src', 4, 1), 'Pusha': '11',
        'Pushf': 'if protected() { 3 } else { 4 }',
        'Ret': '5', 'Ret_imm': '5', 'Retf': '13', 'Retf_imm': '14',
        'Salc': '3',
        'Setcc': 'if dst.is_mem { (if condition(c) { 3 } else { 4 }) } else { (if condition(c) { 4 } else { 3 }) }',
        'Shld_cl': rm('dst', 4, 3), 'Shld_imm': rm('dst', 3, 2), 'Shrd_cl': rm('dst', 4, 3), 'Shrd_imm': rm('dst', 3, 2),
        'Test_al_imm8': '1', 'Test_ax_imm': '1',
        'Test_rm8_imm8': rm('a', 2, 1, BOTH), 'Test_rm8_imm8_alias': rm('a', 2, 1, BOTH), 'Test_rm_imm': rm('a', 2, 1, BOTH), 'Test_rm_imm_alias': rm('a', 2, 1, BOTH),
        'Test_rm8_r8': rm('a', 2, 1), 'Test_rm_r': rm('a', 2, 1),
        'Wait': None, 'Xchg_ax_r': '3', 'Xchg_rm8_r8': rm('a', 5, 3), 'Xchg_rm_r': rm('a', 5, 3), 'Xlat': '4',
    }
    # (A rotate through the carry by a count: 8 to 30, here 8 and three clocks in four a place.)
    rc = '(op == ShiftOp::Rcl || op == ShiftOp::Rcr)'
    if b in ('Shift_rm8_1', 'Shift_rm_1'):
        return rm('dst', 4, 3)
    if b in ('Shift_rm8_cl', 'Shift_rm_cl'):
        return f'(if {rc} {{ 8 + (((CL & 0x1F) as u32) * 3) / 4 }} else {{ 3 }}) + (if dst.is_mem {{ 1 + {IDX("dst")} }} else {{ 0 }})'
    if b in ('Shift_rm8_imm8', 'Shift_rm_imm8'):
        return f'(if {rc} {{ 8 + (((n & 0x1F) as u32) * 3) / 4 }} else {{ 2 }}) + (if dst.is_mem {{ 2 + {IDX("dst")} }} else {{ 0 }})'
    return T.get(b)

def pick(var, cases, other):
    """An if-chain on `var`: {value or tuple of values: expression}."""
    out = ''
    for k, v in cases.items():
        ks = k if isinstance(k, tuple) else (k,)
        out += 'if %s { %s } else ' % (' || '.join('%s == %d' % (var, x) for x in ks), v)
    return out + '{ %s }' % other

ARITH = lambda add, mul, com, div: pick('r', {(0, 4, 5): add, 1: mul, (2, 3): com}, div)
ESC = 'if m.is_mem { ' + pick('e', {
    0: ARITH(10, 11, 4, 73), 4: ARITH(10, 14, 4, 73), 2: ARITH(25, 23, 16, 85), 6: ARITH(27, 25, 18, 87),
    1: pick('r', {0: 3, (2, 3): 7, 4: 44, 5: 4, 6: 67}, 3),
    3: pick('r', {0: 10, (2, 3): 31}, 6),
    5: pick('r', {0: 3, (2, 3): 8, 4: 131, 6: 154}, 3),
}, pick('r', {0: 14, (2, 3): 31, 4: 85, 5: 14, 6: 174}, 31)) + ' } else { ' + pick('e', {
    (0, 4, 6): ARITH(10, 16, 4, 73),
    1: pick('r', {(0, 1): 4, (2, 3): 3,
                  4: pick('m.index', {0: 6, 1: 3, 4: 4}, 8),
                  5: pick('m.index', {(0, 6): 4}, 8),
                  6: pick('m.index', {0: 200, 1: 260, 2: 235, 3: 260, 4: 18, 5: 100}, 3)},
             pick('m.index', {0: 100, 1: 250, 2: 85, 3: 330, 4: 25, 5: 31}, 300)),
    2: 5,
    3: pick('m.index', {2: 7, 3: 17}, 3),
    5: pick('r', {(4, 5): 4}, 3),
}, 3) + ' }'

out = ['''// Execution cycles of each 80486 instruction, from Intel's published
// counts (the i486 column of the public "80x86 Integer Instruction Set
// (8088 - Pentium)" list), by `research/i486/table.py`. Do not edit: edit
// that.
//
// Not measured. The 286's and 386's tables are fitted to cycle traces of
// the chips; no such traces of a 486 were found, so this is a datasheet's
// table and can be no better than it. The counts assume what the
// datasheet does: the instruction and its data in the cache. The board
// charges nothing for system memory (`Cpu486`), so an entry here is the
// instruction's whole count; an access to anything else (an adapter, the
// ROM, a port) adds its bus cycles as on the 386.
//
// Of the 486's penalties: a clock for an index register and a clock for
// a displacement with an immediate are here (the kinds' `ea`, bits 0 and
// 1), and a clock a prefix. Not here: the clock when an address uses a
// register the instruction before wrote, and anything of the cache.
// The FPU's counts are the list's too; its instructions' own penalties
// (a denormal, a NaN) are not here.
// An access that crosses a dword costs 3 clocks.

use i486dx::{I486DX};
use alu::{AluOp};

timing on I486DX {''']
missing = []
for k in keys:
    e = entry(k)
    if e is None:
        missing.append(k)
        continue
    out.append(f'    {k} => {e};')
out += [
    '    // What the 486 adds.',
    '    Bswap => 1;',
    '    Xadd_rm8_r8 => if dst.is_mem { 4 } else { 3 };',
    '    Xadd_rm_r<16> => if dst.is_mem { 4 } else { 3 };',
    '    Xadd_rm_r<32> => if dst.is_mem { 4 } else { 3 };',
    '    // (7 to 10 to memory, by whether they were equal.)',
    '    Cmpxchg_rm8_r8 => if dst.is_mem { 8 } else { 6 };',
    '    Cmpxchg_rm_r<16> => if dst.is_mem { 8 } else { 6 };',
    '    Cmpxchg_rm_r<32> => if dst.is_mem { 8 } else { 6 };',
    '    Invlpg => 12;',
    '    Invd => 4;',
    '    Wbinvd => 5;',
    '    Cpuid => 14;',
    '    // The protected mode\'s own (the 386\'s table has none: its traces are of real mode).',
    '    Sgdt => 10;', '    Sidt => 10;', '    Lgdt => 11;', '    Lidt => 11;',
    '    Sldt => if dst.is_mem { 3 } else { 2 };', '    Str => if dst.is_mem { 3 } else { 2 };',
    '    Lldt => 11;', '    Ltr => 20;', '    Verr => 11;', '    Verw => 11;',
    '    Lar<16> => 11;', '    Lar<32> => 11;', '    Lsl<16> => 10;', '    Lsl<32> => 10;', '    Arpl => 9;',
    '    Smsw => if dst.is_mem { 3 } else { 2 };', '    Lmsw => 13;',
    '    Mov_r_cr => 4;', '    Mov_cr_r => if n == 0 { 16 } else { 4 };',
    '    Mov_r_dr => 10;', '    Mov_dr_r => 11;', '    Mov_r_tr => 4;', '    Mov_tr_r => 6;',
    '    // The FPU, by the escape (`e`), the ModRM\'s middle field (`r`) and, in a register form, its last',
    '    // (`m.index`). Where the list gives a range, its middle.',
    '    Esc => ' + ESC + ';',
    '    Wait => 1;',
    '    // A prefix is a clock (a repeat\'s is in its instruction\'s count).',
    '    SegOverride => 1;', '    SegOverrideFsGs => 1;', '    OperandSize => 1;', '    AddressSize => 1;', '    Lock => 1;',
    '    split => if conceded("aligned_time") { 0 } else if (address & 3) + width > 4 { 3 } else { 0 };',
    '    fault => 30;',
    '    interrupt => 26;',
    '}',
]
print('\n'.join(out))
if missing != ['Wait']:
    print('no count for: ' + ' '.join(missing), file=sys.stderr)
