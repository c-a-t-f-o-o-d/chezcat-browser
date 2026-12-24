//! Drawings shared by the tests of image files and of drawings in a page. Each
//! covers one way to write a length. The font size is 10 and the viewport is
//! 40 by 20.
const R: u32 = 0xffff0000;
const N: u32 = 0;

/// A drawing of 40 by 20, and the colors at some points of its left part.
pub(super) type Case = (&'static str, &'static [(usize, usize, u32)]);

pub(super) const LENGTHS: &[Case] = &[
    // Attributes and properties of shapes.
    ("<rect width='calc(50% - 5px)' height='20' fill='red'/>", &[(14, 5, R), (15, 5, N)]),
    ("<rect style='width:calc(5px + 1em)' height='20' fill='red'/>", &[(14, 5, R), (15, 5, N)]),
    ("<rect style='width:calc((1em + 2px) * 2 - 9px)' height='20' fill='red'/>", &[(14, 5, R), (15, 5, N)]),
    ("<rect width='calc(5px + 10)' height='20' fill='red'/>", &[(5, 5, N)]),
    ("<rect width='calc(5px - 9px)' height='20' fill='red'/>", &[(0, 5, N)]),
    ("<rect width='calc(5px' height='20' fill='red'/>", &[(4, 5, R), (5, 5, N)]),
    ("<rect width='1.5em' height='20' fill='red'/>", &[(14, 5, R), (15, 5, N)]),
    ("<rect width='3ex' height='20' fill='red'/>", &[(14, 5, R), (15, 5, N)]),
    ("<rect width='3ch' height='20' fill='red'/>", &[(14, 5, R)]),
    ("<circle cx='calc(25% + 0px)' cy='50%' r='calc(1em / 2)' fill='red'/>", &[(6, 10, R), (13, 10, R), (4, 10, N), (15, 10, N)]),
    // Stroke values use the diagonal of the viewport for percentages.
    ("<path d='M0 10H20' stroke='red' stroke-width='calc(2px * 4)'/>", &[(5, 6, R), (5, 5, N)]),
    ("<path d='M0 10H20' stroke='red' stroke-width='.8em'/>", &[(5, 6, R), (5, 5, N)]),
    ("<path d='M0 10H20' stroke='red' stroke-width='8' stroke-dasharray='calc(1em / 2)'/>", &[(4, 10, R), (6, 10, N), (11, 10, R)]),
    ("<path d='M0 10H20' stroke='red' stroke-width='8' stroke-dasharray='5' stroke-dashoffset='.5em'/>", &[(4, 10, N), (6, 10, R)]),
    // Attributes of paint servers, markers and masks.
    ("<linearGradient id='g' gradientUnits='userSpaceOnUse' x1='1em' x2='calc(1em + .01px)'><stop stop-color='red'/><stop offset='1' stop-color='blue'/></linearGradient><rect width='20' height='20' fill='url(#g)'/>", &[(9, 5, R), (10, 5, 0xff0000ff)]),
    ("<pattern id='p' patternUnits='userSpaceOnUse' width='1em' height='20'><rect width='.5em' height='20' fill='red'/></pattern><rect width='20' height='20' fill='url(#p)'/>", &[(4, 5, R), (6, 5, N), (12, 5, R), (17, 5, N)]),
    ("<marker id='m' markerUnits='userSpaceOnUse' markerWidth='1em' markerHeight='1em' refY='calc(50% + 0px)'><rect width='99' height='99' fill='red'/></marker><path d='M5 10H6' marker-start='url(#m)'/>", &[(6, 6, R), (14, 14, R), (16, 10, N)]),
    ("<mask id='m' maskUnits='userSpaceOnUse' x='0' y='0' width='1em' height='20'><rect width='40' height='20' fill='#fff'/></mask><rect width='20' height='20' fill='red' mask='url(#m)'/>", &[(9, 5, R), (10, 5, N)]),
    // Transforms, opacity and nested viewports.
    ("<rect width='10' height='20' fill='red' style='transform:translate(calc(1em - 5px))'/>", &[(4, 5, N), (5, 5, R), (14, 5, R), (15, 5, N)]),
    ("<rect width='20' height='20' fill='red' style='opacity:calc(3 - 2)'/>", &[(5, 5, R)]),
    ("<rect width='20' height='20' fill='red' style='fill-opacity:calc(50% * 2)'/>", &[(5, 5, R)]),
    ("<rect width='20' height='10' fill='red' style='transform:rotate(calc(45deg * 2)) translate(0,calc(-2 * 5px))'/>", &[(5, 5, R), (9, 19, R), (10, 5, N)]),
    ("<rect width='10' height='20' fill='red' style='transform:scaleX(calc(1 + 50%))'/>", &[(5, 5, R), (12, 5, N)]),
    ("<rect width='10' height='20' fill='red' style='transform:scaleX(calc(100% * 1.5))'/>", &[(14, 5, R), (15, 5, N)]),
    ("<rect width='10' height='20' fill='red' style='transform:rotate(180deg);transform-origin:calc(50% - 10px) 1em'/>", &[(9, 5, N), (10, 5, R), (19, 5, R), (20, 5, N)]),
    ("<rect width='10' height='20' fill='red' style='transform:translate(5)'/>", &[(0, 5, R), (10, 5, N)]),
    // Results outside of the valid range move into it.
    ("<path d='M0 10H20' stroke='red' stroke-width='calc(1px - 9px)'/>", &[(5, 10, N)]),
    ("<path d='M0 10H20' stroke='red' stroke-width='8' style='stroke-width:-1px'/>", &[(5, 6, R), (5, 5, N)]),
    ("<radialGradient id='g' gradientUnits='userSpaceOnUse' cx='1em' cy='1em' r='calc(1em - 9px)'><stop stop-color='red'/><stop offset='1' stop-color='blue'/></radialGradient><rect width='20' height='20' fill='url(#g)'/>", &[(5, 5, 0xff0000ff), (15, 15, 0xff0000ff)]),
    // Filter functions and regions.
    ("<rect width='10' height='20' fill='red' style='filter:opacity(calc(25% * 4)) blur(calc(1em - 20px))'/>", &[(9, 5, R), (10, 5, N)]),
    ("<filter id='f' filterUnits='userSpaceOnUse' x='0' y='0' width='calc(1em / 2)' height='2em'><feOffset/></filter><rect width='20' height='20' fill='red' filter='url(#f)'/>", &[(4, 5, R), (5, 5, N)]),
    ("<svg width='calc(25% + .5em)' height='1em'><rect width='99' height='99' fill='red'/></svg>", &[(14, 5, R), (15, 5, N), (5, 11, N)]),
    ("<svg width='20' height='20'><rect width='calc(50% + 5px)' height='20' fill='red'/></svg>", &[(14, 5, R), (15, 5, N)]),
];

/// Lengths of the window, which is the drawing itself for an image file.
pub(super) const WINDOW: &[Case] = &[
    ("<rect width='50vw' height='50vh' fill='red'/>", &[(19, 5, R), (20, 5, N), (5, 10, N)]),
    ("<rect width='50vmax' height='50vmin' fill='red'/>", &[(19, 5, R), (20, 5, N), (5, 10, N)]),
    ("<rect style='width:calc(25vw + 5px)' height='20' fill='red'/>", &[(14, 5, R), (15, 5, N)]),
    ("<path d='M0 10H20' stroke='red' stroke-width='40vh'/>", &[(5, 6, R), (5, 5, N)]),
];
