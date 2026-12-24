//! Drawings shared by the tests of image files and of drawings in a page. Each
//! covers one rule about values that are wrong, missing or unusual.
const R: u32 = 0xffff0000;
const B: u32 = 0xff0000ff;
const K: u32 = 0xff000000;
const N: u32 = 0;

/// A drawing of 40 by 20, and the colors at some points of its left part.
pub(super) type Case = (&'static str, &'static [(usize, usize, u32)]);

pub(super) const PAINT_VALUES: &[Case] = &[
    ("<rect width='20' height='20' fill='hsl(0,100%,50%)'/>", &[(5, 5, R)]),
    ("<rect width='20' height='20' fill='hsla(240,100%,50%,1)'/>", &[(5, 5, B)]),
    ("<rect width='20' height='20' fill='rgb(100%,0%,0%)'/>", &[(5, 5, R)]),
    ("<rect width='20' height='20' fill='color(srgb 1 0 0)'/>", &[(5, 5, R)]),
    ("<rect width='20' height='20' fill='hwb(0 0% 0%)'/>", &[(5, 5, R)]),
    ("<rect width='20' height='20' fill='lab(0 0 0)'/>", &[(5, 5, K)]),
    ("<rect width='20' height='20' fill='oklch(0 0 0)'/>", &[(5, 5, K)]),
    ("<rect width='20' height='20' fill='nonsense'/>", &[(5, 5, K)]),
    ("<g fill='red'><rect width='20' height='20' fill='nonsense'/></g>", &[(5, 5, R)]),
    ("<g fill='red'><rect width='20' height='20' fill='rgb(1,2)'/></g>", &[(5, 5, R)]),
    ("<g fill='red'><rect width='20' height='20' fill=''/></g>", &[(5, 5, R)]),
    ("<g fill='red'><rect width='20' height='20' style='fill:nonsense'/></g>", &[(5, 5, R)]),
    ("<g fill='red'><rect width='20' height='20' style='fill:url(a b)'/></g>", &[(5, 5, R)]),
    ("<rect width='20' height='20' fill='url(#none)'/>", &[(5, 5, N)]),
    ("<rect width='20' height='20' fill='url(#none) red'/>", &[(5, 5, R)]),
    ("<rect width='20' height='20' fill='url(#none) none'/>", &[(5, 5, N)]),
    ("<rect id='a' width='20' height='20' fill='url(#a) red'/>", &[(5, 5, R)]),
    ("<rect width='20' height='20' fill='url(other.svg#a) red'/>", &[(5, 5, R)]),
    ("<rect width='20' height='20' fill='context-fill'/>", &[(5, 5, N)]),
    ("<rect width='20' height='20' fill='red' color='nonsense'/>", &[(5, 5, R)]),
    ("<g color='red'><rect width='20' height='20' fill='currentColor' color='nonsense'/></g>", &[(5, 5, R)]),
    ("<rect width='20' height='20' style='--c:red;fill:var(--c)'/>", &[(5, 5, R)]),
    ("<rect width='20' height='20' style='fill:var(--c,red)'/>", &[(5, 5, R)]),
    ("<g fill='red'><rect width='20' height='20' style='fill:var(--c)'/></g>", &[(5, 5, R)]),
];

pub(super) const PAINTING_PROPERTIES: &[Case] = &[
    ("<rect width='20' height='20' fill='red' opacity='nonsense'/>", &[(5, 5, R)]),
    ("<rect width='20' height='20' fill='red' fill-opacity='7'/>", &[(5, 5, R)]),
    ("<rect width='20' height='20' fill='red' fill-opacity='-7'/>", &[(5, 5, N)]),
    ("<rect width='20' height='20' fill='red' fill-opacity='nonsense'/>", &[(5, 5, R)]),
    ("<rect width='20' height='20' fill='red' fill-rule='nonsense'/>", &[(5, 5, R)]),
    ("<rect width='20' height='20' fill='red' vector-effect='nonsense'/>", &[(5, 5, R)]),
    ("<rect width='20' height='20' fill='red' vector-effect='non-scaling-size'/>", &[(5, 5, R)]),
    ("<rect width='20' height='20' fill='red' style='isolation:nonsense;mix-blend-mode:nonsense'/>", &[(5, 5, R)]),
    ("<rect width='20' height='20' fill='red' visibility='nonsense' display='nonsense' overflow='nonsense'/>", &[(5, 5, R)]),
    ("<rect width='20' height='20' fill='red' color-interpolation='nonsense' image-rendering='nonsense'/>", &[(5, 5, R)]),
    ("<rect width='20' height='20' fill='red' clip-path='nonsense' mask='nonsense' filter='nonsense'/>", &[(5, 5, R)]),
    ("<rect width='20' height='20' fill='red' clip-path='url(#none)'/>", &[(5, 5, R)]),
    ("<rect width='20' height='20' fill='red' clip-path='url(other.svg#c)'/>", &[(5, 5, R)]),
    // A mask that is missing counts as a transparent layer.
    ("<rect width='20' height='20' fill='red' mask='url(#none)'/>", &[(5, 5, N)]),
    ("<rect width='20' height='20' fill='red' mask='url(other.svg#m)'/>", &[(5, 5, N)]),
    ("<rect width='20' height='20' fill='red' filter='url(other.svg#f)'/>", &[(5, 5, R)]),
    ("<rect width='20' height='20' fill='red' transform='nonsense'/>", &[(5, 5, R)]),
    ("<rect width='20' height='20' fill='red' transform='translate(5) nonsense(3)'/>", &[(2, 5, R)]),
    ("<path d='M0 10H20' stroke='red' stroke-width='-4'/>", &[(5, 5, N)]),
    ("<g stroke-width='8'><path d='M0 10H20' stroke='red' stroke-width='-4'/></g>", &[(5, 7, R)]),
    ("<g stroke-width='8'><path d='M0 10H20' stroke='red' stroke-width='nonsense'/></g>", &[(5, 7, R)]),
    ("<path d='M0 10H20' stroke='red' stroke-width='8' stroke-linecap='nonsense' stroke-linejoin='nonsense'/>", &[(5, 7, R), (22, 10, N)]),
    ("<path d='M0 10H20' stroke='red' stroke-width='8' stroke-linejoin='miter-clip'/>", &[(5, 7, R)]),
    ("<path d='M0 10H20' stroke='red' stroke-width='8' stroke-linejoin='arcs'/>", &[(5, 7, R)]),
    ("<path d='M0 10H20' stroke='red' stroke-width='8' stroke-dasharray='5 -5'/>", &[(5, 7, R), (12, 10, R)]),
    ("<path d='M0 10H20' stroke='red' stroke-width='8' stroke-dasharray='nonsense' stroke-dashoffset='nonsense'/>", &[(5, 7, R), (12, 10, R)]),
    ("<path d='M0 10H20' stroke='red' stroke-width='8' stroke-dasharray='0 0'/>", &[(5, 7, R), (12, 10, R)]),
    // The outer corner of a miter join, with limits that allow or refuse it.
    ("<path d='M2 18V6H18' fill='none' stroke='red' stroke-width='4' stroke-miterlimit='-1'/>", &[(0, 4, R)]),
    ("<path d='M2 18V6H18' fill='none' stroke='red' stroke-width='4' stroke-miterlimit='.5'/>", &[(0, 4, N), (1, 10, R)]),
    ("<path d='M2 18V6H18' fill='none' stroke='red' stroke-width='4' stroke-miterlimit='0'/>", &[(0, 4, N), (1, 10, R)]),
];

pub(super) const SHAPES_AND_LENGTHS: &[Case] = &[
    ("<rect width='nonsense' height='20' fill='red'/>", &[(5, 5, N)]),
    ("<rect width='-5' height='20' fill='red'/>", &[(5, 5, N)]),
    ("<rect width='20' height='20' x='nonsense' y='3furlong' fill='red'/>", &[(5, 5, R)]),
    ("<rect width='20' height='20' rx='-4' fill='red'/>", &[(0, 0, R)]),
    ("<rect width='20' height='20' rx='nonsense' ry='nonsense' fill='red'/>", &[(0, 0, R)]),
    ("<circle cx='10' cy='10' r='-5' fill='red'/>", &[(10, 10, N)]),
    ("<circle cx='10' cy='10' r='nonsense' fill='red'/>", &[(10, 10, N)]),
    ("<ellipse cx='10' cy='10' rx='-5' ry='5' fill='red'/>", &[(10, 10, R)]),
    ("<rect width='2rem' height='20' fill='red'/>", &[(29, 10, R)]),
    ("<rect width='40q' height='20' fill='red'/>", &[(20, 10, R)]),
    ("<rect width='20' height='20' style='width:nonsense' fill='red'/>", &[(5, 5, R)]),
    ("<path d='M0 0H20V20H0Z L nonsense' fill='red'/>", &[(5, 5, R)]),
    ("<path d='M0 0H20V20H0Z M 5' fill='red'/>", &[(5, 5, R)]),
    ("<path d='nonsense' fill='red'/>", &[(5, 5, N)]),
    ("<path d='L 5 5 H 20' fill='red'/>", &[(5, 5, N)]),
    ("<polygon points='0,0 20,0 20,20 0,20 9' fill='red'/>", &[(5, 5, R)]),
    ("<polygon points='0,0 20,0 20,20 0,20 nonsense' fill='red'/>", &[(5, 5, R)]),
    ("<svg width='20' height='20' viewBox='nonsense' preserveAspectRatio='nonsense'><rect width='20' height='20' fill='red'/></svg>", &[(5, 5, R)]),
    ("<svg width='20' height='20' viewBox='0 0 -4 4'><rect width='20' height='20' fill='red'/></svg>", &[(5, 5, R)]),
    ("<svg width='nonsense' height='20'><rect width='20' height='20' fill='red'/></svg>", &[(5, 5, R)]),
    ("<use href='#none'/><use href='other.svg#a'/><use/><use href='nonsense'/>", &[(5, 5, N)]),
    ("<image width='20' height='20' href='other.png'/><image width='20' height='20'/><image/>", &[(5, 5, N)]),
    ("<unknown><rect width='20' height='20' fill='red'/></unknown>", &[(5, 5, N)]),
    ("<rect width='20' height='20' fill='red'><title>t</title><unknown/><desc>d</desc></rect>", &[(5, 5, R)]),
    ("<rect width='20' height='20' fill='red' onclick='x()' unknown='1' data-a='2'/><script>x()</script>", &[(5, 5, R)]),
    ("<rect width='20' height='20' fill='red'><animate attributeName='width' from='20' to='0' dur='1s' begin='9s'/></rect>", &[(5, 5, R)]),
];

pub(super) const GRADIENTS: &[Case] = &[
    ("<linearGradient id='g' gradientUnits='nonsense'><stop stop-color='red'/></linearGradient><rect width='20' height='20' fill='url(#g)'/>", &[(5, 5, R)]),
    ("<linearGradient id='g' x1='.5' x2='.5' spreadMethod='nonsense'><stop stop-color='blue'/><stop offset='1' stop-color='red'/></linearGradient><rect width='20' height='20' fill='url(#g)'/>", &[(5, 5, R)]),
    ("<linearGradient id='g' gradientTransform='nonsense' x1='nonsense'><stop stop-color='red'/></linearGradient><rect width='20' height='20' fill='url(#g)'/>", &[(5, 5, R)]),
    ("<linearGradient id='g'/><rect width='20' height='20' fill='url(#g) red'/>", &[(5, 5, N)]),
    ("<linearGradient id='g'><stop offset='nonsense' stop-color='red'/><stop offset='1' stop-color='red' stop-opacity='nonsense'/></linearGradient><rect width='20' height='20' fill='url(#g)'/>", &[(5, 5, R)]),
    ("<linearGradient id='g'><stop stop-color='nonsense'/></linearGradient><rect width='20' height='20' fill='url(#g)'/>", &[(5, 5, K)]),
    ("<linearGradient id='g'><stop offset='-3' stop-color='red'/><stop offset='50%' stop-color='red'/><stop offset='.2' stop-color='blue'/></linearGradient><rect width='20' height='20' fill='url(#g)'/>", &[(5, 5, R), (15, 5, B)]),
    ("<linearGradient id='g' href='#h'/><linearGradient id='h' href='#g'><stop stop-color='blue'/></linearGradient><rect width='20' height='20' fill='url(#g) red'/>", &[(5, 5, B)]),
    ("<linearGradient id='g' href='#none'><stop stop-color='red'/></linearGradient><rect width='20' height='20' fill='url(#g)'/>", &[(5, 5, R)]),
    ("<linearGradient id='g' href='#r'/><rect id='r' width='20' height='20' fill='url(#g) red'/>", &[(5, 5, N)]),
    ("<linearGradient id='g' href='other.svg#a'><stop stop-color='red'/></linearGradient><rect width='20' height='20' fill='url(#g)'/>", &[(5, 5, R)]),
    ("<radialGradient id='g' r='0'><stop stop-color='blue'/><stop offset='1' stop-color='red'/></radialGradient><rect width='20' height='20' fill='url(#g)'/>", &[(5, 5, R)]),
    ("<radialGradient id='g' r='-1'><stop stop-color='red'/></radialGradient><rect width='20' height='20' fill='url(#g)'/>", &[(5, 5, R)]),
    // A focus outside the end circle paints a cone. Nothing is drawn beside it.
    ("<radialGradient id='g' gradientUnits='userSpaceOnUse' cx='20' cy='10' r='4' fx='4' fy='10'><stop stop-color='red'/><stop offset='1' stop-color='red'/></radialGradient><rect width='28' height='20' fill='url(#g)'/>",
        &[(20, 10, R), (12, 10, R), (4, 1, N), (1, 10, N), (12, 1, N)]),
    ("<linearGradient id='g' gradientTransform='scale(0)'><stop stop-color='blue'/></linearGradient><rect width='20' height='20' fill='url(#g)'/>", &[(5, 5, N)]),
    ("<linearGradient id='g'><stop stop-color='red'/></linearGradient><path d='M0 10H20' stroke-width='8' stroke='url(#g) blue'/>", &[(5, 10, B)]),
];

pub(super) const PATTERNS_MARKERS_AND_CLIPS: &[Case] = &[
    ("<pattern id='p' patternUnits='nonsense' patternContentUnits='nonsense' width='1' height='1'><rect width='20' height='20' fill='red'/></pattern><rect width='20' height='20' fill='url(#p)'/>", &[(5, 5, R)]),
    ("<pattern id='p' width='0' height='1'><rect width='20' height='20' fill='red'/></pattern><rect width='20' height='20' fill='url(#p) blue'/>", &[(5, 5, N)]),
    ("<pattern id='p' width='-1' height='1'><rect width='20' height='20' fill='red'/></pattern><rect width='20' height='20' fill='url(#p)'/>", &[(5, 5, N)]),
    ("<pattern id='p' width='nonsense' height='1' patternTransform='nonsense'><rect width='20' height='20' fill='red'/></pattern><rect width='20' height='20' fill='url(#p)'/>", &[(5, 5, N)]),
    ("<pattern id='p' width='1' height='1'><rect width='20' height='20' fill='url(#p) red'/></pattern><rect width='20' height='20' fill='url(#p)'/>", &[(5, 5, R)]),
    ("<pattern id='p' width='1' height='1' href='#g'/><linearGradient id='g'/><rect width='20' height='20' fill='url(#p)'/>", &[(5, 5, N)]),
    ("<marker id='m' orient='nonsense' markerUnits='nonsense' refX='nonsense' markerWidth='nonsense' viewBox='nonsense'/><path d='M0 10H20' stroke='red' stroke-width='8' marker-start='url(#m)'/>", &[(5, 7, R)]),
    ("<marker id='m' markerWidth='-3'><rect width='9' height='9'/></marker><path d='M0 10H20' stroke='red' stroke-width='8' marker='url(#m)'/>", &[(5, 7, R)]),
    ("<path d='M0 10H20' stroke='red' stroke-width='8' marker='url(#none)' marker-mid='nonsense'/>", &[(5, 7, R)]),
    ("<clipPath id='c' clipPathUnits='nonsense'><rect width='10' height='20'/></clipPath><rect width='20' height='20' fill='red' clip-path='url(#c)'/>", &[(5, 5, R), (15, 5, N)]),
    ("<mask id='m' maskUnits='nonsense' maskContentUnits='nonsense' mask-type='nonsense'><rect width='10' height='20' fill='#fff'/></mask><rect width='20' height='20' fill='red' mask='url(#m)'/>", &[(5, 5, R), (15, 5, N)]),
    ("<clipPath id='c'><rect width='10' height='20' clip-path='url(#c)'/></clipPath><rect width='20' height='20' fill='red' clip-path='url(#c)'/>", &[(5, 5, R), (15, 5, N)]),
    ("<mask id='m' x='nonsense' width='-1'><rect width='10' height='20' fill='#fff'/></mask><rect width='20' height='20' fill='red' mask='url(#m)'/>", &[]),
];

pub(super) const STYLE_SHEETS: &[Case] = &[
    ("<style>rect:has(a){fill:blue} .a{fill:red}</style><rect class='a' width='20' height='20'/>", &[(5, 5, R)]),
    ("<style>:lang(en){fill:blue} .a{fill:red}</style><rect class='a' width='20' height='20'/>", &[(5, 5, R)]),
    ("<style>svg|rect{fill:blue} .a{fill:red}</style><rect class='a' width='20' height='20'/>", &[(5, 5, R)]),
    ("<style>:nonsense{fill:blue} ::part(a){fill:blue} .a{fill:red}</style><rect class='a' width='20' height='20'/>", &[(5, 5, R)]),
    ("<style>@import 'a.css'; @font-face{font-family:x;src:url(a.woff)} @nonsense{} .a{fill:red}</style><rect class='a' width='20' height='20'/>", &[(5, 5, R)]),
    ("<style>@keyframes k{from{fill:blue}} .a{fill:red;animation:k 1s;transition:all 1s;cursor:pointer}</style><rect class='a' width='20' height='20'/>", &[(5, 5, R)]),
    ("<style>@media print{.a{fill:blue}} @media all{.a{fill:red}}</style><rect class='a' width='20' height='20'/>", &[(5, 5, R)]),
    ("<style>.a{fill:red;fill:nonsense;fill:oklch(nonsense)}</style><rect class='a' width='20' height='20'/>", &[(5, 5, R)]),
    ("<style>:root{--c:red} .a{fill:var(--c)}</style><rect class='a' width='20' height='20'/>", &[(5, 5, R)]),
    ("<style>.a{fill:red</style><rect class='a' width='20' height='20'/>", &[(5, 5, R)]),
];
