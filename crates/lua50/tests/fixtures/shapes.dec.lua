local l1 = 1
local l2 = 2
local l3 = 3
local l4 = { 5, 6, name = "t", ["Shops - Markups"] = 1.5, ["end"] = true, [l1] = l2, 7 }
local l5 = {
  x = 1,
  y = 2,
  z = { 1, 2, { w = 3 } },




  f = function(a1_1, a2_1)
    return a2_1
  end,
}
local l6 = 0
while not (not (l6 < 10) or not (l1 < l2) and l3 == 2) do
  l6 = l6 + 1
  if l6 == 5 then
    break
  end
end
while true do
  if 20 < l6 then
    break
  end
  l6 = l6 + 1
end
repeat
  l6 = l6 - 1
  if l6 < 3 then
    break
  end
until l6 <= 0 or l4.name == nil
for l7 = 1, 10 do
  if 5 < l7 then
    break
  end
end
for l8, l9 in pairs(l4) do
  if l9 == nil then
    break
  end
end
local l10 = l1 and l2 or l3
local l11 = l1 or l2
local l12 = not l1 and not l2
local l13 = l1 == l2
local l14 = l1 < l2 and l2 <= l3
local l15 = l1 ~= l2
local l16 = l2 < l1 == (l3 < l2)
l1, l2 = l2, l1
l1, l2, l3 = l3, l1, l2
l4.x, l4.y = l5.x, l5.y
local l17, l18 = Pair()
l5:method(l1, l2):other("s")
Global.field.sub = l5.z[3].w
x1, x2 = 1, 2
if l1 then
  if l2 then
    l3 = 1
  else
    l3 = 2
  end
elseif l2 then
  l3 = 3
else
  l3 = 4
end
if not l1 or l2 and l3 then
  return
end











local function l19(a1_1)
  if a1_1 <= 1 then
    return 1
  end
  return a1_1 * l19(a1_1 - 1)
end










function T.Method(a1_1, a2_1, a3_1)
  local l1_1 = a2_1 and a3_1
  return l1_1, a2_1 or a3_1
end
return l1 .. l2 .. l3, (l1 .. l2) .. l3, l1 .. l2 .. l3
