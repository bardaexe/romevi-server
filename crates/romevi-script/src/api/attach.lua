-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Objects and vehicles fastened to something: `object:AttachTo` and `vehicle:AttachTo`, as
-- `player:AttachTo` (player.lua, whose target and option checks these use). The server keeps them
-- (P.attachEntity(id, target, bone, ox, oy, oz, rx, ry, rz, collision) -> ok, why;
-- P.detachEntity(id) -> boolean; P.entityAttachedTo(id) -> target, bone, ox, oy, oz, rx, ry, rz,
-- collision; P.attachedTo(target) -> ids of players and entities).
local api, P = ...

for _, class in ipairs({ 'Object', 'Vehicle' }) do
    local Class, noun = api.Extend(class), class:lower()
    Class:Method('AttachTo', function(self, target, options)
        local where = noun .. ':AttachTo'
        local to = api.AttachTarget(where, target)
        local at, offset, rotation, collision = api.AttachOptions(where, options)
        if not P.attachEntity then return false, 'gone' end
        local ok, why = P.attachEntity(self.Id, to, at, offset.x, offset.y, offset.z, rotation.x,
            rotation.y, rotation.z, collision)
        if ok then return true end
        return false, why
    end)
    Class:Method('Detach', function(self)
        return P.detachEntity ~= nil and P.detachEntity(self.Id) == true
    end)
    Class:Method('GetAttachedTo', function(self)
        if not P.entityAttachedTo then return nil end
        return api.Attachment(P.entityAttachedTo(self.Id))
    end)
end

for _, class in ipairs({ 'Entity', 'Player' }) do
    api.Extend(class):Method('GetAttachedEntities', function(self)
        local list = {}
        for _, id in ipairs(P.attachedTo and P.attachedTo(self.Id) or {}) do
            local entity = api.EntityOf(id)
            if entity then list[#list + 1] = entity end
        end
        return list
    end)
end
