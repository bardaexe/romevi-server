local register, call = __registerExport, __callExport
__registerExport, __callExport = nil, nil
exports = setmetatable({}, {
    __call = function(_, name, fn) register(name, fn) end,
    __index = function(_, resource)
        return setmetatable({}, {
            __index = function(_, name)
                return function(_, ...) return call(resource, name, ...) end
            end
        })
    end
})
