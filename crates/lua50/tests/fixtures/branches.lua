-- if/elseif/else, comparisons, and/or/not, x == nil.
function Classify(a, b)
	if a == nil then
		return "none"
	elseif a < b and not (a == 0) then
		return "less"
	elseif a >= b or b ~= 1 then
		return "other"
	else
		return a <= b
	end
end
local x = Classify(1, 2) or "default"
local y = x and 1 or 2
local z = not y
if y == nil then z = 5 end
if x ~= "less" then z = 6 end
