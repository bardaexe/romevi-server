// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where the game's gas stations are: the server's own list, so no player's game says that it stands
//! at one.
//!
//! The places are what the game's map gives for its locations of the kind `gasstation` (build
//! 1.0.2.1, asked for all over the map with `_FIND_CLOSEST_LOCATION_OF_TYPE` and
//! `_GET_LOCATION_BLIP_COORDS`). One of them was visited and is a gas station with its pumps within a
//! few metres of the place. A station that is missing here sells nothing.

/// Each station's place on the map, in metres.
const STATIONS: [[f32; 3]; 49] = [
    [-6860.2, 543.3, 4.0],
    [-6393.9, -6403.4, 3.9],
    [-6229.5, -761.2, 8.5],
    [-6529.5, -199.0, 9.9],
    [-6331.1, 2774.9, 13.2],
    [-6343.1, 3517.2, 7.9],
    [-5319.5, 1114.4, 58.3],
    [-5294.7, 3565.4, 65.9],
    [-5765.3, 6618.3, 15.9],
    [-4827.4, -3392.6, 3.4],
    [-4085.0, -2374.8, 27.7],
    [-4486.1, 241.5, 10.5],
    [-3986.7, 2123.4, 7.2],
    [-4045.8, 7190.4, 67.7],
    [-3634.8, 750.0, 5.1],
    [-3358.7, 2797.6, 13.6],
    [-3266.9, 4252.0, 30.9],
    [-3309.5, 8002.8, 30.2],
    [-2807.0, -3423.4, 5.6],
    [-3254.9, -2954.4, 9.8],
    [-2746.1, 917.3, 5.0],
    [-2818.0, 4487.0, 24.8],
    [-3145.2, 6981.0, 140.6],
    [-2015.0, -5346.8, 6.1],
    [-2348.3, -3481.9, 10.1],
    [-2584.1, -3037.6, 11.7],
    [-1678.5, -2191.1, 6.1],
    [-1595.5, -667.4, 3.9],
    [-1997.7, 175.5, 5.1],
    [-2058.8, 1133.7, 8.0],
    [-1825.8, 2707.3, 20.5],
    [-2671.6, 4151.4, 25.2],
    [-1403.1, 6347.5, 43.0],
    [-1081.1, -896.5, 3.8],
    [-1559.2, -61.9, 5.0],
    [-1090.5, 721.2, 6.7],
    [-985.0, 1598.7, 3.7],
    [-1426.9, 2496.7, 15.9],
    [-778.7, 2926.9, 10.4],
    [-1295.6, 6358.1, 42.0],
    [-1056.3, 203.9, 4.6],
    [-755.6, 669.5, 2.0],
    [-93.3, 1925.9, 4.2],
    [-24.2, 2219.7, 4.3],
    [-298.3, 4209.4, 6.0],
    [935.9, 2898.4, 7.4],
    [162.5, 4024.5, 6.5],
    [1626.3, 132.7, 2.2],
    [1647.0, 1745.5, 4.8],
];

/// How far from its place a station's pumps are at most, along the ground and in height, in
/// metres. Wide enough for a large forecourt.
const FORECOURT: f32 = 40.0;
const STOREY: f32 = 12.0;

/// Whether `position` is at a gas station.
pub(crate) fn at_station(position: [f32; 3]) -> bool {
    STATIONS.iter().any(|station| {
        let [x, y, z] = [0, 1, 2].map(|axis| position[axis] - station[axis]);
        x.hypot(y) <= FORECOURT && z.abs() <= STOREY
    })
}

/// A gas station, for the tests of other modules.
#[cfg(test)]
pub(crate) const A_STATION: [f32; 3] = STATIONS[0];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_at_a_station_only_beside_one() {
        let [x, y, z] = A_STATION;
        for near in [[x, y, z], [x + 30.0, y, z], [x, y - 30.0, z + 5.0]] {
            assert!(at_station(near), "{near:?}");
        }
        for far in [
            [x + 60.0, y, z],
            [x, y, z + 50.0],
            [0.0; 3],
            [f32::NAN, y, z],
        ] {
            assert!(!at_station(far), "{far:?}");
        }
    }
}
