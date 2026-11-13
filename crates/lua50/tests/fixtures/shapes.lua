-- Control flow and expression shapes: loops with compound conditions, break in every loop kind,
-- values built with and/or, comparisons as values, swaps, methods, mixed constructors and keys
-- that need brackets.
local a, b, c = 1, 2, 3
local t = { 5, 6, name = "t", ["Shops - Markups"] = 1.5, ["end"] = true, [a] = b, 7 }







local u = { x = 1, y = 2, z = { 1, 2, { w = 3 } }, f = function(self, v) return v end }
local i = 0
while i < 10 and (a < b or c ~= 2) do
	i = i + 1
	if i == 5 then break end
end
while true do
	if i > 20 then break end
	i = i + 1
end
repeat
	i = i - 1
	if i < 3 then break end
until i <= 0 or t.name == nil
for k = 1, 10 do
	if k > 5 then break end
end
for k, v in pairs(t) do
	if v == nil then break end
end
local both = a and b or c
local either = a or b
local neither = not a and not b
local same = a == b
local less = a < b and b <= c
local flag = not (a == b)
local pick = (a > b) == (b > c)
a, b = b, a
a, b, c = c, a, b
t.x, t.y = u.x, u.y
local first, second = Pair()
u:method(a, b):other("s")
Global.field.sub = u.z[3].w
x1, x2 = 1, 2
if a then
	if b then c = 1 else c = 2 end
elseif b then
	c = 3
else
	c = 4
end
if not a or b and c then return end






























local function fact(n)
	if n <= 1 then return 1 end
	return n * fact(n - 1)
end












function T.Method(self, p, q)
	local r = p and q
	return r, p or q
end
return a .. b .. c, (a .. b) .. c, a .. (b .. c)
