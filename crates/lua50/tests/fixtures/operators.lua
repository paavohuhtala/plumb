-- Operators: concat of several operands, pow, unary minus, and mixed constants.
local x = 3
local y = x ^ 2 + -x * 4 / 2 - 1
local s = "a" .. x .. "b" .. y .. "c"
return s, y ^ 0.5
