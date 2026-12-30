# Number comparisons

The game compares numbers with a tolerance of `0.00001`. A value this close to 0
counts as 0.

This shows in Sudden Death at 90 FPS and 1x speed. The bar of 370 loses a third per
frame, and floating-point arithmetic leaves about `0.000000000004` after 1110
frames. With the tolerance, the bar is empty then and not one frame later.

Confirmed by recordings at 90 FPS and 1x speed: fights that ended one
frame late without the tolerance end on the recorded frame with it.
