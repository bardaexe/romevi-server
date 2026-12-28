// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `bucket:SetWeatherPlan` and `bucket:GetWeatherForecast` from scripts: what they refuse, and
//! the forecast's shape. When the steps fall due is `world::routing::plan`'s to test.

use crate::resources::api::storage;
use crate::resources::tests::Fixture;
use romevi_script::Runtime;

#[test]
fn a_weather_plan_is_checked_and_its_forecast_read() {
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
        "weather",
        "scripts = ['server.lua']",
        r#"
        local function fails(pattern, fn, ...)
            local ok, why = pcall(fn, ...)
            assert(not ok, 'expected a failure: ' .. pattern)
            assert(tostring(why):find(pattern), tostring(why))
        end
        local five, zero = Bucket.Get(5), Bucket.Get(0)
        local plan = five.SetWeatherPlan

        -- The game's own weather: nothing to forecast.
        assert(#five:GetWeatherForecast() == 0)

        -- A plan: its first step now, then the rest, in game hours.
        assert(five:SetWeatherPlan({
            { weather = 'CLEAR', hours = 2 },
            { weather = 0x1234, hours = 1.5 },
            { weather = -1, hours = 3 },
        }) == true)
        assert(five:GetWeather() == Hash.Of('CLEAR'))
        local forecast = five:GetWeatherForecast()
        assert(#forecast == 3, #forecast)
        assert(forecast[1].weather == Hash.Of('CLEAR') and forecast[1].startsIn == 0)
        assert(forecast[1].hours > 1.9 and forecast[1].hours <= 2)
        assert(forecast[2].weather == 0x1234 and forecast[2].hours == 1.5)
        assert(forecast[3].weather == 4294967295 and forecast[3].hours == 3)
        assert(forecast[3].startsIn - forecast[2].startsIn == 1.5)
        -- Cut to the hours ahead: what starts within them.
        assert(#five:GetWeatherForecast(1) == 1 and #five:GetWeatherForecast(3) == 2)
        assert(#five:GetWeatherForecast(0) == 1)

        -- SetWeather ends it; so does nil or an empty list, which keep the weather.
        assert(five:SetWeather('CLEAR'))
        forecast = five:GetWeatherForecast()
        assert(#forecast == 1 and forecast[1].hours == nil and forecast[1].startsIn == 0)
        assert(five:SetWeatherPlan({ { weather = 0x1234, hours = 1 }, { weather = 'CLEAR', hours = 1 } }))
        assert(five:SetWeatherPlan({}) and five:GetWeather() == 0x1234)
        assert(#five:GetWeatherForecast() == 1)
        assert(five:SetWeatherPlan(nil) and five:GetWeather() == 0x1234)

        -- What it refuses.
        fails('bucket:SetWeatherPlan: argument 1 %(steps%) must be a table or nil, not a string', plan, five, 'rain')
        fails('argument 1 %(steps%[1%]%) is a table', plan, five, { 'CLEAR' })
        fails('argument 1 %(steps%[1%].weather%) must not be empty', plan, five, { { weather = '', hours = 1 } })
        fails('argument 1 %(steps%[1%].weather%) is a name or a 32%-bit hash', plan, five, { { weather = 4294967296, hours = 1 } })
        fails('argument 1 %(steps%[1%].weather%) is a weather, not 0', plan, five, { { weather = 0, hours = 1 } })
        fails('argument 1 %(steps%[2%].hours%) must be a number', plan, five,
            { { weather = 'CLEAR', hours = 1 }, { weather = 'CLEAR' } })
        fails('argument 1 %(steps%[1%].hours%) is above 0, not 0', plan, five, { { weather = 'CLEAR', hours = 0 } })
        fails('argument 1 %(steps%[1%].hours%) is above 0, not %-1', plan, five, { { weather = 'CLEAR', hours = -1 } })
        local many = {}
        for i = 1, 49 do many[i] = { weather = 'CLEAR', hours = 1 } end
        fails('argument 1 %(steps%) has at most 48 steps, not 49', plan, five, many)
        fails('argument 1 %(steps%) lasts at most 168 game hours in all, not 169', plan, five,
            { { weather = 'CLEAR', hours = 100 }, { weather = 'CLEAR', hours = 69 } })
        fails('argument 1 %(steps%) has no value at 2', plan, five,
            { { weather = 'CLEAR', hours = 1 }, nil, { weather = 'CLEAR', hours = 1 } })
        fails('bucket:GetWeatherForecast: argument 1 %(hours%) is 0 or more, not %-1', five.GetWeatherForecast, five, -1)
        fails('bucket:GetWeatherForecast: argument 1 %(hours%) must be a number', five.GetWeatherForecast, five, 'day')
        assert(five:GetWeather() == 0x1234, 'refusals change nothing')

        -- Bucket 0 is the server's here.
        fails("bucket:SetWeatherPlan: bucket 0's weather and time are the server's here", plan, zero,
            { { weather = 'CLEAR', hours = 1 } })
        fails("bucket:SetWeatherPlan: bucket 0's weather and time are the server's here", plan, zero, {})
        assert(#zero:GetWeatherForecast() == 0, "the server's weather is the game's own")
        "#,
    );
    let bundles = crate::resources::catalog::load_selected(&fixture.0, &["weather".into()]).bundles;
    runtime.start(&bundles[0].scripts).unwrap();
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
}
