-- Globals, calls, a method call and a constant-folded table access.
count = 0
name = "lamp"
function Describe(obj, label)
	local text = label .. ": " .. obj.name
	print(text, obj:Size(), nil)
	return text
end
obj = { name = "chair", Size = function(self) return 3 end }
Describe(obj, "item")
obj.name = obj["name"]
