STEPS = """
sh setprop debug.stremiotv.log 1
start
wait 9
ok
wait 20
shot d0
home
wait 6
down
wait 3
shot d1
right
wait 1
right
wait 4
shot d2
ok
wait 26
shot d3
down
wait 2.5
shot d4
back
wait 1
back
wait 1
back
wait 6
shot d5
home
wait 5
down
wait 3
left
left
left
left
wait 2
shot d6
sh dumpsys meminfo io.github.skolebot.stremiotv | grep -E "TOTAL PSS|Graphics|Native Heap|Java Heap|Code"
"""
