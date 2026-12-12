# Script natives the framework uses

Handler offsets and the 64-bit id the previous framework stored with each. Names come from what
the framework does with them; see GAME.md for the calling convention.

| # | Id | Handler (image offset) | Used by |
| --- | --- | --- | --- |
| 0 | `D1F0E9882BD42914` | `+0x3c07510` | 0x1801af8e0, 0x1801afae0, 0x1801b0110, 0x1801b10e0 |
| 1 | `6C660BB25792A0F9` | `+0x3c09d00` | 0x1801b4730, 0x1801b7fc0, 0x1801bb780, 0x1801c0700 |
| 2 | `91D0AAF83DCF226A` | `+0x3c09ed0` | 0x1801bb980, 0x1801bc710, 0x1801c0700 |
| 3 | `53E25C7ADC65CCAE` | `+0x3c136d0` | 0x1801bb2e0 |
| 4 | `BA3B9AE430D463F9` | `+0x3c13b80` | 0x1801bb2e0, 0x1801d4510 |
| 5 | `3BD903475A3C78C9` | `+0x3c14370` | 0x1801ad4c0, 0x1801b90d0, 0x1801bae10 |
| 6 | `F7D1A79123E63D77` | `+0x3c12f00` | 0x1801bae10 |
| 7 | `9268240B607556B2` | `+0x4bd5cb0` | 0x1801bae10 |
| 8 | `F043FD1068E2C789` | `+0x4bd95e0` | 0x1801bae10 |
| 9 | `A95AB1D54ED7C88F` | `+0x4bd83b0` | 0x1801b90d0, 0x1801bae10 |
| 10 | `B0E190742894A84B` | `+0x44c5be0` | 0x1801b9de0 |
| 11 | `D464F8E521B3E7B4` | `+0x44c09c0` | 0x1801dbd20 |
| 12 | `E890D75D3AD79003` | `+0x44c1430` | 0x1801dbd20 |
| 13 | `D3F03E97A81BA832` | `+0x44c14b0` | 0x1801dbd20 |
| 14 | `FF5F4068312543A6` | `+0x4bd0ea0` | 0x1801dbd20 |
| 15 | `0E3B205C046D5EFD` | `+0x4bd0500` | 0x1801dbd20 |
| 16 | `ED6A4B3D621CD89C` | `+0x4bd1ab0` | 0x1801dbd20 |
| 17 | `A7E3A4AAB81B1688` | `+0x4bd1410` | 0x1801dbd20 |
| 18 | `18AFB44582A4E077` | `+0x3c0ddb0` | 0x1801ae250, 0x1801b90d0, 0x1801bd2c0, 0x1801c0700 |
| 19 | `FB1F984EF51BF79E` | `+0x44c6ef0` | 0x1801bad50 |
| 20 | `6DEF2C9A2589560C` | `+0x3c0a460` | 0x1801b7fc0, 0x1801bb210, 0x1801bd2c0, 0x1801c0d50 |
| 21 | `3CD34B701F635079` | `+0x3c0a7b0` | 0x1801b7fc0 |
| 22 | `95BE623A0D24F67E` | `+0x3c0a880` | 0x1801b7fc0, 0x1801bba60, 0x1801bd2c0 |
| 23 | `0121BBE16337CEB2` | `+0x3c14d00` | catalogued only |
| 24 | `91692E90E3664484` | `+0x3c14f10` | catalogued only |
| 25 | `E5D157829F6B52FE` | `+0x4bf5050` | 0x1801b7fc0 |
| 26 | `E2DA35F466854298` | `+0x4bf5e90` | 0x1801b7fc0 |
| 27 | `8F49AC9944BF22DD` | `+0x4a85110` | 0x1801b7fc0 |
| 28 | `61E3F9C208A4F29D` | `+0x4bf8ea0` | 0x1801b4730, 0x1801b7920 |
| 29 | `3465D18749B305EB` | `+0x4a93160` | catalogued only |
| 30 | `9DB903CF05D701C5` | `+0x4461060` | 0x1801b0480, 0x1801b4730, 0x1801e7a50, 0x1801ea0a0 |
| 31 | `622A2E49ED7C4747` | `+0x44695e0` | 0x1801b0480, 0x1801b4730, 0x1801e7a50, 0x1801ea0a0 |
| 32 | `D742B065B5269106` | `+0x4460770` | 0x1801b10e0, 0x1801b1710, 0x1801b44c0, 0x1801b4730 |
| 33 | `F848F103C6D37271` | `+0x445f9b0` | 0x1801b4730, 0x1801e7a50, 0x1801ea0a0 |
| 34 | `EA19D1F9563AA0E3` | `+0x4a84370` | 0x1801b7920, 0x1801b7fc0 |
| 35 | `834CDF67555CB075` | `+0x44bd5c0` | 0x1801b4730, 0x1801b6e30, 0x1801b7920 |
| 36 | `F6740262543ACD06` | `+0x3e885a0` | 0x1801ae250, 0x1801bc710 |
| 37 | `465FE2ABC5781BB4` | `+0x4a82950` | 0x1801bc710, 0x1801bd2c0 |
| 38 | `32F80E5ECB9E97D7` | `+0x4bd1930` | 0x1801bc710, 0x1801bd2c0 |
| 39 | `26A8372BB81C7A4F` | `+0x4501320` | 0x1801bc710, 0x1801d3db0, 0x1801e6810, story isolation (0x1801ea860) |
| 40 | `B41E31626C906982` | `+0x4503140` | 0x1801bc710 |
| 41 | `158C3F087DC97878` | `+0x3c09f50` | 0x1801adac0, 0x1801ae250, 0x1801bc710 |
| 42 | `742054EA53D89812` | `+0x3c13be0` | 0x1801ad4c0, 0x1801adac0, 0x1801ae250, 0x1801b90d0 |
| 43 | `F467A691A6ACDFDF` | `+0x3cd1e40` | 0x1801bc710 |
| 44 | `A7D6A859FDAD2D4A` | `+0x3cd1fc0` | 0x1801bc710 |
| 45 | `770BD74372134FD0` | `+0x4a881d0` | 0x1801b90d0 |
| 46 | `AB6883F352096D4D` | `+0x4a8eca0` | 0x1801b90d0 |
| 47 | `C7A4753FEECEA54C` | `+0x44c5f80` | 0x1801b90d0 |
| 48 | `F485D0741C588BD1` | `+0x3e843b0` | 0x1801b90d0 |
| 49 | `3374F13934AF2850` | `+0x3c0c570` | 0x1801bd180, 0x1801ded20 |
| 50 | `9959D871B7A60E03` | `+0x3cd46a0` | 0x1801bd2c0 |
| 51 | `73934974EDACB3CB` | `+0x4bcfb50` | 0x1801bd2c0 |
| 52 | `EEBC537984918413` | `+0x3c0d1a0` | 0x1801adac0 |
| 53 | `D2AD278166CB163B` | `+0x3c0d050` | 0x1801adac0 |
| 54 | `B23102F044E65382` | `+0x3c063a0` | 0x1801adac0 |
| 55 | `92E8F3C3EA28A89F` | `+0x3c0a3e0` | 0x1801ad4c0, 0x1801adac0 |
| 56 | `29C0E72B968EA831` | `+0x4bd88b0` | 0x1801ad700 |
| 57 | `88C97E5E37D82C5F` | `+0x3e91db0` | 0x1801ae250 |
| 58 | `6D738559B1B46693` | `+0x3e83400` | 0x1801ae250 |
| 59 | `11DC91E6D75B42D3` | `+0x3e90b70` | 0x1801ae250 |
| 60 | `1D4867B52FB3052E` | `+0x3e86760` | 0x1801ae250 |
| 61 | `D6A6DBC9C781CF9A` | `+0x4bc66a0` | 0x1801aeba0 |
| 62 | `C8A5C85240DA1476` | `+0x4bdb410` | 0x1801aeba0 |
| 63 | `7D62226D37F58B53` | `+0x4bda5d0` | 0x1801aeba0 |
| 64 | `9D26A0FB82422FB7` | `+0x4bcd6a0` | 0x1801aeba0 |
| 65 | `6A33BF09560E28AE` | `+0x4a93910` | catalogued only |
| 66 | `29BE432D90B37A53` | `+0x4bce880` | 0x1801b7920 |
| 67 | `355B131B1FAD3E4E` | `+0x4a8a720` | 0x1801b7920 |
| 68 | `27C85A0306D96E51` | `+0x4bf4fc0` | 0x1801b7920 |
| 69 | `04D21127C5AD3A60` | `+0x3cd69a0` | 0x1801fd2b0 |
| 70 | `6D40C881B2E5A6F3` | `+0x3cd53c0` | 0x1801fd2b0 |
| 71 | `5E2192A205C1C357` | `+0x3e92010` | 0x1801fd2b0 |
| 72 | `030EFF3E882056A7` | `+0x3e85700` | 0x1801d59e0 |
| 73 | `D8B095E444631F88` | `+0x44ca780` | catalogued only |
| 74 | `20E10293D13ADD21` | `+0x4bd8960` | catalogued only |
| 75 | `5E3FC76785AA9EBC` | `+0x4bdb5e0` | catalogued only |
| 76 | `292E82253C0F6216` | `+0x44604e0` | 0x1801e7a50 |
| 77 | `895CEAF912BFC7FF` | `+0x44fcdc0` | catalogued only |
| 78 | `0430B50DC8065BD9` | `+0x3cd48c0` | 0x1801e6810, story isolation (0x1801ea860) |
| 79 | `6F9A64F38E2B40A7` | `+0x3cce040` | 0x1801e6810, story isolation (0x1801ea860) |
| 80 | `93551A734004CA67` | `+0x4503310` | story isolation (0x1801ea860) |
| 81 | `D21824F5CAB09D98` | `+0x4460540` | not yet traced |
| 82 | `62CC82FFB7FEBD6A` | `+0x44c9430` | not yet traced |
| 83 | `03D84ECC9F9C8B14` | `+0x4a92990` | not yet traced |
| 84 | `6F1E15F3E06E2BBB` | `+0x4a90fd0` | not yet traced |
| 85 | `C729E2B501205689` | `+0x4a908c0` | not yet traced |
| 86 | `09692FFDAAB262AC` | `+0x44bbfe0` | not yet traced |
| 87 | `BF7F4C4E327D05E8` | `+0x44bdb20` | 0x1801fdf90 |
| 88 | `B8555AB50D3C3625` | `+0x44c2080` | not yet traced |
| 89 | `84D05DA82C78BBE9` | `+0x44bce30` | not yet traced |
| 90 | `AD6886E212DF34E0` | `+0x445fe00` | story isolation (0x1801ea860) |
| 91 | `13D4BE90ACAD1FDA` | `+0x3cd2f10` | story isolation (0x1801ea860) |
| 92 | `8B7745B99260A055` | `+0x4bd10a0` | not yet traced |
| 93 | `5ACCC56D14E3983C` | `+0x3ddf420` | 0x1801a3f50 |
| 94 | `0D120D5EBD49A211` | `+0x3ddf2c0` | 0x1801a3380, 0x1801a3990 |
| 95 | `BF15E5AD7812AD51` | `+0x4468b10` | 0x1801a3680 |
| 96 | `DA47D31E9BE29968` | `+0x4500980` | not yet traced |
| 97 | `2DFE46C8D8A0DAA1` | `+0x45013e0` | not yet traced |
| 98 | `37B27ED0E86B4B03` | `+0x3c14f80` | not yet traced |
| 99 | `34DBCCABDC3002B3` | `+0x445dbe0` | 0x1801bbbe0 |
| 100 | `9D5FCC36F5C8DF0E` | `+0x4469e80` | not yet traced |
| 101 | `AD4630A3414E9FF6` | `+0x3c0ce60` | not yet traced |
| 102 | `294E68AB82610485` | `+0x3c08a00` | not yet traced |
| 103 | `1B6C104179335083` | `+0x445c750` | not yet traced |
| 104 | `99BABF1DDA091077` | `+0x446a220` | not yet traced |
