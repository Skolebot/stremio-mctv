STEPS = """
start
wait 12
shot first
back
wait 3
shot home
back
wait 2
shot side
right
down
wait 2
shot row
down right right
wait 2
shot posters
back
wait 1
down right ok
wait 9
shot playing
up
wait 2
shot buttons
up ok
wait 2
shot words
back back back
wait 3
shot film
sh pm grant io.github.skolebot.tvhome android.permission.READ_TV_LISTINGS
homestart
wait 5
shot H1
up
wait 2
shot H2
down down
wait 2
shot H3
hold ok
wait 1
shot H4
back
sh settings put secure enabled_accessibility_services io.github.skolebot.tvhome/io.github.skolebot.tvhome.Button; settings put secure accessibility_enabled 1
wait 3
start
wait 4
home
wait 3
shot H5
twice
wait 3
shot H6
back
menu
wait 1
back
up
wait 1
up ok
wait 2
shot H7
sh dumpsys activity activities | grep -i "mResumedActivity"
sh dumpsys meminfo io.github.skolebot.tvhome | grep -E "TOTAL PSS|Graphics:|Native Heap:"
"""
