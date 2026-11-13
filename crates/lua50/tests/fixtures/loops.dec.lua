local l1 = 0
for l2 = 1, 10 do
  l1 = l1 + l2
end
for l3 = 10, 1, -2 do
  l1 = l1 - l3
end
local l4 = { 4, 5, 6 }
for l5, l6 in l4 do
  l1 = l1 + l5 * l6
end
for l7, l8 in ipairs(l4) do
  if 5 < l8 then
    break
  end
end
local l9 = 3
while 0 < l9 do
  l9 = l9 - 1
end
repeat
  l9 = l9 + 1
until 2 <= l9
