// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `Bucket` from scripts: buckets opened, set and deleted.

use crate::resources::api::storage;
use crate::resources::tests::Fixture;
use romevi_script::Runtime;

/// The routing bucket calls: a resource's entity moved to a bucket, the bucket's settings, and
/// deleting it (its entities leave the world); bucket 0 refused where it follows the server.
#[test]
fn resources_open_set_and_delete_routing_buckets() {
    let fixture = Fixture::new();
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    let db = storage::open(&fixture.0.join("framework.sqlite")).unwrap();
    let mut runtime = Runtime::new();
    storage::install(
        &mut runtime,
        db,
        Some(std::sync::Arc::downgrade(&server.shared)),
    );
    fixture.resource(
        "instances",
        "scripts = ['server.lua']",
        r#"
        -- Nobody is here: no player to move, and every bucket is 0's.
        assert(Player.Get(1) == nil and #Bucket.Get(3):GetPlayers() == 0)
        assert(not pcall(Bucket.Get, -1))
        local car = Vehicle.Create(0x1234, Vector3(10.0, 20.0, 1.0))
        assert(car:GetBucket() == Bucket.Get(0))
        assert(not pcall(car.SetBucket, car, -1))
        car:SetBucket(7)
        local seven = Bucket.Get(7)
        assert(car:GetBucket() == seven and seven.Id == 7)
        local open = Bucket.All()
        assert(#open == 2 and open[1].Id == 0 and open[2] == seven)
        assert(#seven:GetPlayers() == 0)
        seven:SetPopulationEnabled(false)
        seven:SetEntityLockdown('strict')
        seven:SetEntityLockdown('relaxed')
        assert(not pcall(seven.SetEntityLockdown, seven, 'locked'))
        -- Its own time and weather; bucket 0 follows the server's.
        seven:SetTime(6, 30)
        seven:SetTimeFrozen(true)
        local hour, minute = seven:GetTime()
        assert(hour == 6 and minute == 30)
        assert(not pcall(seven.SetTime, seven, 24, 0))
        seven:SetWeather(Hash.Of('CLEAR'))
        assert(seven:GetWeather() == Hash.Of('CLEAR'))
        local zero = Bucket.Get(0)
        assert(zero:GetWeather() == nil)
        assert(not pcall(zero.SetTime, zero, 6, 0))
        assert(not pcall(zero.SetWeather, zero, 1))
        assert(not pcall(zero.SetTimeFrozen, zero, true))
        -- Closed: its entities leave the world; bucket 0 is never closed.
        assert(seven:Close() == true)
        assert(not car:Exists())
        assert(seven:Close() == false)
        assert(not pcall(zero.Close, zero))
        assert(#Bucket.All() == 1)
        "#,
    );
    let bundles =
        crate::resources::catalog::load_selected(&fixture.0, &["instances".into()]).bundles;
    runtime.start(&bundles[0].scripts).unwrap();
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
    assert!(server.shared.vehicles().is_empty());
}
