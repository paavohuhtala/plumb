
function MakeCounter(a1_1)
  local l1_1 = a1_1
  return function(a1_2) l1_1 = l1_1 + a1_2 return 

function() l1_1 = l1_1 + 1 return l1_1 end end
end
local l1 = {}
for l2 = 1, 3 do
  local l3 = l2 * 2





  l1[l2] = function() return l2 + l3 end
end
function Outer(a1_1)
  return function(a1_2) return 
function(a1_3) return a1_1 + a1_2 + a1_3 end end
end
