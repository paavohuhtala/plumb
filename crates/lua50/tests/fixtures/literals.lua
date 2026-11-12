-- Number and string constants: negative, fractional, large, and strings with NUL and high bytes.
local a, b, c = -1, 0.25, 123456789012
local d, e, f = 1e300, 3.14159265358979, -0.0001
local s1, s2, s3 = "", "a\0b", "\255\128x"
local s4 = "quote\" back\ tab\t nl\n"
local nothing = nil
print(a, b, c, d, e, f, s1, s2, s3, s4, nothing, 2 ^ 10, -a, s1 .. s2 .. s3)
