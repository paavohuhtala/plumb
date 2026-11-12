-- Closures capturing locals, SETUPVAL, CLOSE in a loop, nested three deep.
function MakeCounter(start)
	local n = start
	local function bump(step)
		n = n + step
		return function()
			n = n + 1
			return n
		end
	end
	return bump
end
local fns = {}
for i = 1, 3 do
	local j = i * 2
	fns[i] = function() return i + j end
end
function Outer(a)
	return function(b)
		return function(c)
			return a + b + c
		end
	end
end
