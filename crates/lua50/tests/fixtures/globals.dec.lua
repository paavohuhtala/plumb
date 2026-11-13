count = 0
name = "lamp"

function Describe(a1_1, a2_1)
  local l1_1 = a2_1 .. ": " .. a1_1.name
  print(l1_1, a1_1:Size(), nil)
  return l1_1
end
obj = { name = "chair", Size = function(a1_1) return 3 end }
Describe(obj, "item")
obj.name = obj.name
