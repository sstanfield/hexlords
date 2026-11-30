# The README's screenshots

How each picture in `docs/screenshots` is made, so that a documentation
review can take them all again (it should: a screen that changed shows in
them). They are taken from a clean copy of the committed assets, so that
nothing untracked (a map of one's own, a picture set) gets into them, with a
place of its own for the saved games, so that the new game screen lists
none. A window is 1024 x 768 points (2048 x 1536 pixels at 2x) and the
editor's 1280 x 800; each is halved to that with `sips -Z` (macOS; any
scaler will do). Look at every one before it goes in.

```sh
mkdir -p target/shots/clean target/shots/saves target/shots/empty
git archive HEAD assets | tar -x -C target/shots/clean
cargo build -p hexlords -p mapeditor
C=target/shots/clean
A="--assets $C/assets --map $C/assets/maps/continent --saves target/shots/saves"
P="--players red=person,blue=passive,green=passive,yellow=passive --seed 3"
B="click:13:7,cursor:12:17,click:11:23,wait:3000,turn,wait:3000,turn,wait:3000,turn,wait:3000,cursor:11:20,click:10:16,click:11:23"
```

| Picture | Command (then halve it) |
|---|---|
| `continent.png` | `target/debug/hexlords $A --screenshot continent.png --script "enter,minus,hover:14:13"` |
| `rounds.png` | `target/debug/hexlords $A --mode rounds --screenshot rounds.png --script "click:13:7,click:11:16,wait:300"` |
| `battle.png` | `target/debug/hexlords $A $P --screenshot battle.png --script "$B,wait:3000"` |
| `log.png` | `target/debug/hexlords $A $P --screenshot log.png --script "$B,wait:3000,enter,wait:6000,esc,turn,wait:3000,key:l,wait:300"` |
| `cities.png` | `target/debug/hexlords $A --screenshot cities.png --script "key:o,press:build_1,press:build_3,point:end_turn,tab,tab,right,right"` |
| `production.png` | `target/debug/hexlords $A --screenshot production.png --script "key:o,press:build_1,press:build_3,turn*2,key:o,wait:300"` |
| `new_game.png` | `target/debug/hexlords --assets $C/assets --saves target/shots/empty --screenshot new_game.png --script "press:map_0,wait:300"` |
| `simulation.png` | `target/debug/hexlords --headless --assets $C/assets --map $C/assets/maps/continent --seed 5 --rounds 30 --save sim.save`, then `target/debug/hexlords --assets $C/assets --saves target/shots/saves --replay sim.save --screenshot simulation.png --script "space,cursor:22:11,click:22:11,wait:300"` |
| `tiles.png` | `target/debug/hexlords --assets $C/assets --map $C/assets/maps/example.map --saves target/shots/saves --screenshot tiles.png --script "plus,plus,cursor:12:13"` |
| `editor.png` | in `$C`: `mapeditor --assets assets assets/maps/continent --screenshot editor.png --script "cursor:22:30"` |
| `editor_cities.png` | in `$C`: `mapeditor --assets assets assets/maps/continent --screenshot editor_cities.png --script "press:mode_cities,press:city_row_1,press:city_unit_produce_3"` |

A recipe that no longer shows what its caption says (a click on a hex that
changed, a button with another id) is mended here in the same change as the
picture, and the README's caption follows the picture.
