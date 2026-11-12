-- A vararg function, arg, and calls that pass and return everything.
function Sum(...)
	local s = 0
	for i = 1, arg.n do
		s = s + arg[i]
	end
	return s, unpack(arg)
end
print(Sum(1, 2, 3))
local function pass(...) return Sum(unpack(arg)) end
