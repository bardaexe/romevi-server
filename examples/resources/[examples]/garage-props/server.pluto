-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- The prop this resource streams (stream/garage_shelf.zdr), and where it stands.
local SHELF = 'garage_shelf'
local SHELF_AT = Vector3(-995.0, -2705.0, 20.0)

local placed = nil

-- Place the shelf once: it is one object of the shared world, for everyone.
local function place()
    if placed or not Assets.Has(SHELF) then
        return
    end
    placed = Object.Create(SHELF, SHELF_AT)
    print(('garage-props: placed %s (%d bytes, from %s)'):format(
        SHELF, Assets.Info(SHELF).size, Assets.Info(SHELF).resource))
end

-- A player's game has every streamed asset: the shelf can be shown to them.
Assets.OnReady(function(player)
    print(('garage-props: %s has the streamed assets'):format(player.Name))
    place()
end)

-- A player's game did not take them: say why on the console.
Assets.OnFailed(function(player, reason)
    print(('garage-props: %s has no streamed assets (%s)'):format(player.Name, reason))
end)

-- /assets: where the player's download is.
Command.Register('assets', function(player)
    if not player then
        return
    end
    local progress = Assets.GetProgress(player)
    print(('garage-props: %s is %s, %d of %d bytes'):format(
        player.Name, Assets.GetState(player), progress.bytes, progress.total))
end)

print(('garage-props: streaming %d models'):format(#Assets.List('model')))
