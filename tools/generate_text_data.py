"""Generate the character tables of text layout from pinned Unicode data."""
import argparse
import hashlib
import json
from pathlib import Path


def ranges(text, value):
    """The ranges of code points with a value, joined where they touch."""
    found = []
    for line in text.splitlines():
        fields = [field.strip() for field in line.split('#', 1)[0].split(';')]
        if len(fields) < 2 or fields[1] != value:
            continue
        ends = [int(end, 16) for end in fields[0].split('..')]
        found.append((ends[0], ends[-1]))
    joined = []
    for first, last in sorted(found):
        assert first <= last <= 0x10ffff
        if joined and first <= joined[-1][1] + 1:
            joined[-1] = (joined[-1][0], max(last, joined[-1][1]))
        else:
            joined.append((first, last))
    assert joined, value
    return joined


CLASSES = 'L R AL EN AN ES ET CS NSM BN B S WS ON LRE RLE LRO RLO PDF LRI RLI FSI PDI'.split()
LONG = {'Left_To_Right': 'L', 'Right_To_Left': 'R', 'Arabic_Letter': 'AL', 'European_Terminator': 'ET'}


def records(text):
    """The fields of each line, without comments."""
    for line in text.splitlines():
        line = line.split('#', 1)[0].strip()
        if line:
            yield [field.strip() for field in line.split(';')]


def bidi_classes(text):
    """Runs of code points of one class other than L. Points that the file
    does not list have the class of its last fitting `@missing` line."""
    classes = bytearray(0x110000)
    missing = [line.split(':', 1)[1].split(';') for line in text.splitlines() if line.startswith('# @missing:')]
    assert missing
    for points, name in [(points.strip(), LONG[name.strip()]) for points, name in missing] + list(records(text)):
        ends = [int(end, 16) for end in points.split('..')]
        classes[ends[0]:ends[-1] + 1] = bytes([CLASSES.index(name)]) * (ends[-1] - ends[0] + 1)
    runs, first = [], 0
    for point in range(1, len(classes) + 1):
        if point == len(classes) or classes[point] != classes[first]:
            if classes[first]:
                runs.append((first, point - 1, classes[first]))
            first = point
    return runs


def spans(text):
    """Runs of code points with one value, as its place in the sorted names."""
    values = {}
    for points, name in records(text):
        ends = [int(end, 16) for end in points.split('..')]
        values.update(dict.fromkeys(range(ends[0], ends[-1] + 1), name))
    names = sorted(set(values.values()))
    runs = []
    for point in sorted(values):
        value = names.index(values[point])
        if runs and runs[-1][1] + 1 == point and runs[-1][2] == value:
            runs[-1] = (runs[-1][0], point, value)
        else:
            runs.append((point, point, value))
    return names, runs


def split_vowels(text, categories):
    """Dependent vowels that are canonically two others."""
    names, runs = spans(categories)
    dependent = {point for first, last, value in runs if names[value] == 'Vowel_Dependent' for point in range(first, last + 1)}
    found = []
    for fields in records(text):
        point, parts = int(fields[0], 16), fields[5].split()
        if point in dependent and parts and not parts[0].startswith('<'):
            assert len(parts) == 2, fields[0]
            found.append((point, int(parts[0], 16), int(parts[1], 16)))
    return sorted(found)


def canonical_parts(text):
    """Characters that are canonically one or two others. One has a zero."""
    found = []
    for fields in records(text):
        parts = fields[5].split()
        if parts and not parts[0].startswith('<'):
            assert len(parts) in (1, 2), fields[0]
            found.append((int(fields[0], 16), int(parts[0], 16), int(parts[1], 16) if len(parts) == 2 else 0))
    return sorted(found)


def combining_classes(text):
    """Runs of marks with one canonical combining class other than zero."""
    runs = []
    for fields in records(text):
        point, value = int(fields[0], 16), int(fields[3])
        if value and runs and runs[-1][1] + 1 == point and runs[-1][2] == value:
            runs[-1] = (runs[-1][0], point, value)
        elif value:
            runs.append((point, point, value))
    return runs


GRAPHEMES = ('Other CR LF Control ZWJ Regional_Indicator Prepend SpacingMark Extend ExtendAlone Linker LinkLetter Consonant '
             'Pictographic L V T LV LVT').split()


def grapheme_classes(breaks, derived, emoji):
    """Runs of one Grapheme_Cluster_Break, divided further where the rules ask
    for Indic_Conjunct_Break or Extended_Pictographic. The syllables of Hangul
    follow from their code points and are left out."""
    classes, conjuncts = {}, {}
    for first, last, value in points(records(breaks), 1):
        classes.update(dict.fromkeys(range(first, last + 1), value))
    for first, last, value in points((fields for fields in records(derived) if fields[1] == 'InCB'), 2):
        conjuncts.update(dict.fromkeys(range(first, last + 1), value))
    pictures = {point for first, last, value in points(records(emoji), 1) if value == 'Extended_Pictographic' for point in range(first, last + 1)}
    runs = []
    for point in sorted(set(classes) | set(conjuncts) | pictures):
        if 0xd800 <= point <= 0xdfff or 0xac00 <= point <= 0xd7a3:
            continue
        value, conjunct = classes.get(point, 'Other'), conjuncts.get(point)
        if point in pictures:
            assert value == 'Other' and conjunct is None, hex(point)
            value = 'Pictographic'
        elif conjunct == 'Consonant':
            assert value == 'Other', hex(point)
            value = 'Consonant'
        elif conjunct == 'Linker':
            assert value in ('Extend', 'Other'), hex(point)
            value = 'Linker' if value == 'Extend' else 'LinkLetter'
        elif conjunct == 'Extend':
            assert value in ('Extend', 'ZWJ'), hex(point)
        elif value == 'Extend':
            value = 'ExtendAlone'
        value = GRAPHEMES.index(value)
        if runs and runs[-1][1] + 1 == point and runs[-1][2] == value:
            runs[-1] = (runs[-1][0], point, value)
        else:
            runs.append((point, point, value))
    return runs


WORDS = ('Other CR LF Newline Extend ZWJ Format Regional_Indicator Katakana Hebrew_Letter ALetter Single_Quote Double_Quote '
         'MidNumLet MidLetter MidNum Numeric ExtendNumLet WSegSpace').split()


def break_classes(text, names):
    """Runs of one class of a file of the text segmentation properties."""
    runs = []
    for first, last, value in sorted(points(records(text), 1)):
        value = names.index(value)
        if runs and runs[-1][1] + 1 == first and runs[-1][2] == value:
            runs[-1] = (runs[-1][0], last, value)
        else:
            runs.append((first, last, value))
    return runs


LINES = ('AL BK CR LF NL SP ZW WJ GL CM ZWJ OP CL CP EX SY IS QU QI QF NS CJ B2 BA HH HY BB HL IN NU PR PO ID EB EM CB RI '
         'AK AP AS VF VI JL JV JT H2 H3 SA SM').split()


def wide_affixes(breaks, widths):
    """Runs of the classes PR and PO with East Asian width A, F or W."""
    wide = {point for first, last, value in points(records(widths), 1) if value in ('A', 'F', 'W') for point in range(first, last + 1)}
    runs = []
    for point in sorted(point for first, last, value in points(records(breaks), 1) if value in ('PR', 'PO')
                        for point in range(first, last + 1) if point in wide):
        if runs and runs[-1][1] + 1 == point:
            runs[-1] = (runs[-1][0], point)
        else:
            runs.append((point, point))
    return runs


def line_classes(breaks, widths, emoji, text):
    """Runs of one Line_Break. AI, SG and XX are AL. Opening and closing
    quotation marks are QI and QF, and the marks among SA are SM. 64 is added
    for East Asian width F, W and H, and 128 for reserved pictures."""
    categories = {}
    start = None
    for line in text.splitlines():
        fields = line.split(';')
        point = int(fields[0], 16)
        if fields[1].endswith(', First>'):
            start = point
            continue
        for assigned in range(point if start is None else start, point + 1):
            categories[assigned] = fields[2]
        start = None
    values = {}
    for first, last, value in points(records(breaks), 1):
        for point in range(first, last + 1):
            category = categories.get(point)
            if value in ('AI', 'SG', 'XX'):
                name = 'AL'
            elif value == 'SA' and category in ('Mn', 'Mc'):
                name = 'SM'
            elif value == 'QU':
                name = {'Pi': 'QI', 'Pf': 'QF'}.get(category, 'QU')
            else:
                name = value
            assert point not in values
            values[point] = LINES.index(name)
    for first, last, value in points(records(widths), 1):
        if value in ('F', 'W', 'H'):
            for point in range(first, last + 1):
                values[point] = values.get(point, 0) | 64
    for first, last, value in points(records(emoji), 1):
        if value == 'Extended_Pictographic':
            for point in range(first, last + 1):
                if point not in categories:
                    values[point] = values.get(point, 0) | 128
    runs = []
    for point in sorted(values):
        value = values[point]
        if value and runs and runs[-1][1] + 1 == point and runs[-1][2] == value:
            runs[-1] = (runs[-1][0], point, value)
        elif value:
            runs.append((point, point, value))
    return runs


ORIENTATIONS = 'R U Tr Tu'.split()


def orientations(text):
    """Runs of one Vertical_Orientation other than R, which is that of the
    code points without a line."""
    assert '# @missing: 0000..10FFFF; R' in text
    return [run for run in break_classes(text, ORIENTATIONS) if run[2]]


def points(lines, field):
    """The first and last point of each line, and one of its fields."""
    for fields in lines:
        ends = [int(end, 16) for end in fields[0].split('..')]
        yield ends[0], ends[-1], fields[field]


def rows(name, note, kind, items):
    lines = [f'/// {note}', f'pub(crate) const {name}: &[{kind}] = &[']
    row = '   '
    for item in items:
        if len(row) + len(item) + 2 > 140:
            lines.append(row)
            row = '   '
        row += f' {item},'
    return lines + [row, '];', '']


def table(name, note, values):
    return rows(name, note, '(u32, u32)', [f'({first:#x}, {last:#x})' for first, last in values])


def generate(source, manifest):
    inputs = {}
    for name, record in manifest['files'].items():
        raw = (source / name).read_bytes()
        assert len(raw) == record['bytes'] and hashlib.sha256(raw).hexdigest() == record['sha256'], name
        inputs[name] = raw.decode('utf-8')
    joining = inputs['DerivedJoiningType.txt']
    lines = [
        f'// Generated by tools/generate_text_data.py from Unicode {manifest["unicode_version"]}.',
        '// Normative Unicode data © Unicode, Inc. See THIRD_PARTY_NOTICES.md.',
        '// Source identities: tools/reference/unicode-text/source.json.',
        '',
    ]
    for name, note, value in [
        ('DUAL_JOINING', 'Letters that join on both sides.', 'D'),
        ('RIGHT_JOINING', 'Letters that join only to the one before them.', 'R'),
        ('LEFT_JOINING', 'Letters that join only to the one after them.', 'L'),
        ('JOIN_CAUSING', 'Characters that make both neighbors join.', 'C'),
        ('TRANSPARENT', 'Characters that joining passes over.', 'T'),
    ]:
        lines += table(name, note, ranges(joining, value))
    lines += rows('BIDI_CLASSES', 'Ranges with a bidirectional class other than L, as its place in ' + ' '.join(CLASSES) + '.', '(u32, u32, u8)',
                  [f'({first:#x}, {last:#x}, {value})' for first, last, value in bidi_classes(inputs['DerivedBidiClass.txt'])])
    mirrored = sorted((int(point, 16), int(other, 16)) for point, other in records(inputs['BidiMirroring.txt']))
    lines += table('MIRRORED', 'Characters and the ones with the mirrored picture.', mirrored)
    brackets = sorted((int(point, 16), int(other, 16), kind == 'o') for point, other, kind in records(inputs['BidiBrackets.txt']))
    lines += rows('BRACKETS', 'Brackets with their partners, and whether they open.', '(u32, u32, bool)',
                  [f'({point:#x}, {other:#x}, {str(opens).lower()})' for point, other, opens in brackets])
    for name, note, file in [
        ('INDIC_KINDS', 'What the characters of Indic scripts are in a syllable', 'IndicSyllabicCategory.txt'),
        ('INDIC_SIDES', 'Where the signs of Indic scripts stand', 'IndicPositionalCategory.txt'),
    ]:
        names, runs = spans(inputs[file])
        lines += rows(f'{name[:-1]}_NAMES', f'{note}: the names for `{name}`.', '&str', [f'"{value}"' for value in names])
        lines += rows(name, f'{note}, as ranges with the place of the name.', '(u32, u32, u8)',
                      [f'({first:#x}, {last:#x}, {value})' for first, last, value in runs])
    lines += rows('SPLIT_VOWELS', 'Vowel signs that stand for two others.', '(u32, u32, u32)',
                  [f'({point:#x}, {first:#x}, {second:#x})' for point, first, second in split_vowels(inputs['UnicodeData.txt'], inputs['IndicSyllabicCategory.txt'])])
    lines += rows('CANONICAL_PARTS', 'Characters that stand for one or two others, or for one and zero.', '(u32, u32, u32)',
                  [f'({point:#x}, {first:#x}, {second:#x})' for point, first, second in canonical_parts(inputs['UnicodeData.txt'])])
    lines += rows('COMBINING_CLASSES', 'Marks with their canonical combining class.', '(u32, u32, u8)',
                  [f'({first:#x}, {last:#x}, {value})' for first, last, value in combining_classes(inputs['UnicodeData.txt'])])
    lines += rows('GRAPHEME_CLASSES', 'What characters are for the rules of grapheme clusters, as the place in ' + ' '.join(GRAPHEMES) + '.', '(u32, u32, u8)',
                  [f'({first:#x}, {last:#x}, {value})' for first, last, value in
                   grapheme_classes(inputs['GraphemeBreakProperty.txt'], inputs['DerivedCoreProperties.txt'], inputs['emoji-data.txt'])])
    lines += rows('WORD_CLASSES', 'What characters are for the rules of words, as the place in ' + ' '.join(WORDS) + '.', '(u32, u32, u8)',
                  [f'({first:#x}, {last:#x}, {value})' for first, last, value in break_classes(inputs['WordBreakProperty.txt'], WORDS)])
    lines += rows('LINE_CLASSES', 'What characters are for the rules of line breaks, as the place in ' + ' '.join(LINES)
                  + '. 64 is added for wide characters, and 128 for reserved pictures.', '(u32, u32, u8)',
                  [f'({first:#x}, {last:#x}, {value})' for first, last, value in
                   line_classes(inputs['LineBreak.txt'], inputs['EastAsianWidth.txt'], inputs['emoji-data.txt'], inputs['UnicodeData.txt'])])
    lines += rows('WIDE_AFFIXES', 'Signs before and after numbers, of the classes PR and PO, that can be as wide as an ideograph.', '(u32, u32)',
                  [f'({first:#x}, {last:#x})' for first, last in wide_affixes(inputs['LineBreak.txt'], inputs['EastAsianWidth.txt'])])
    lines += rows('ORIENTATIONS', 'How characters stand in vertical text, other than on their side, as the place in ' + ' '.join(ORIENTATIONS) + '.', '(u32, u32, u8)',
                  [f'({first:#x}, {last:#x}, {value})' for first, last, value in orientations(inputs['VerticalOrientation.txt'])])
    return '\n'.join(lines[:-1]) + '\n'


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('source', type=Path)
    parser.add_argument('--manifest', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    output = generate(args.source, json.loads(args.manifest.read_text(encoding='utf-8')))
    if args.check:
        assert args.output.read_text(encoding='utf-8') == output, 'Generated text data differs'
    else:
        args.output.write_text(output, encoding='utf-8', newline='\n')


if __name__ == '__main__':
    main()
