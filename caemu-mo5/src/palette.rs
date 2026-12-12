/// Thomson MO5 16-color RGBI palette (0x00RRGGBB format)
pub const MO5_PALETTE: [u32; 16] = [
    0x000000, // 0: Black
    0xFF0000, // 1: Red
    0x00FF00, // 2: Green
    0xFFFF00, // 3: Yellow
    0x0000FF, // 4: Blue
    0xFF00FF, // 5: Magenta
    0x00FFFF, // 6: Cyan
    0xFFFFFF, // 7: White
    0xBBBBBB, // 8: Gray (Pastel Black)
    0xEE7777, // 9: Pink (Pastel Red)
    0x00EE00, // 10: Light Green (Pastel Green)
    0xEEEE77, // 11: Light Yellow (Pastel Yellow)
    0x5555FF, // 12: Light Blue (Pastel Blue)
    0xEE55EE, // 13: Purple (Pastel Magenta)
    0x77EEEE, // 14: Light Cyan (Pastel Cyan)
    0xDDAA55, // 15: Orange
];
