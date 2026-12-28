STEPS = """
sh setprop debug.stremiotv.log 1
start
wait 6
shot a1
wait 8
shot a2
ok
wait 22
shot a3
wait 6
shot a4
down
wait 2
shot a5
down down
wait 3
shot a6
ok
wait 6
shot a7
wait 8
shot a8
ok
wait 14
shot b1
right
wait 1
shot b2
wait 3
held right 2.5
shot b3
wait 4
shot b4
up ok
wait 2
shot b5
back
down down right ok
wait 6
shot b6
back back back
wait 3
ok
wait 11
shot b7
ok
wait 3
home
wait 5
start
wait 5
shot b8
back
wait 3
back
wait 3
shot b9
up up up up
wait 1
left
wait 2
shot c1
down down down ok
wait 9
shot c2
ok
wait 14
shot c3
up
wait 12
shot c4
back
wait 4
shot c5
sh dumpsys meminfo io.github.skolebot.stremiotv | grep -E "TOTAL|Graphics|Native Heap|Java Heap|Code"
sh top -b -n 1 | head -14
"""
