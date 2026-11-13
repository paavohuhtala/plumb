
function Sum(...)
  local l1_1 = 0
  for l2_1 = 1, arg.n do
    l1_1 = l1_1 + arg[l2_1]
  end
  return l1_1, unpack(arg)
end
print(Sum(1, 2, 3))
local l1 = function(...)
  return Sum(unpack(arg))
end
