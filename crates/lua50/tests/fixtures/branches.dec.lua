
function Classify(a1_1, a2_1)
  if a1_1 == nil then
    return "none"
  elseif not (not (a1_1 < a2_1) or a1_1 == 0) then
    return "less"
  elseif not (not (a2_1 <= a1_1) and a2_1 == 1) then
    return "other"
  else
    return a1_1 <= a2_1
  end
end
local l1 = Classify(1, 2) or "default"
local l2 = l1 and 1 or 2
local l3 = not l2
if l2 == nil then
  l3 = 5
end
if l1 ~= "less" then
  l3 = 6
end
