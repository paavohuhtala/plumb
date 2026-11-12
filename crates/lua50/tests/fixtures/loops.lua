-- Numeric and generic for, while, repeat, and a break.
local total = 0
for i = 1, 10 do
	total = total + i
end
for i = 10, 1, -2 do
	total = total - i
end
local t = { 4, 5, 6 }
for k, v in t do
	total = total + k * v
end
for k, v in ipairs(t) do
	if v > 5 then break end
end
local n = 3
while n > 0 do
	n = n - 1
end
repeat
	n = n + 1
until n >= 2
