STEPS = """
start
wait 9
shot home
down
wait 2
shot row
ok
wait 14
shot playing
up
wait 2
shot buttons
up right
wait 1
ok
wait 2
shot words
back back
wait 1
playpause
wait 1
shot pause
back
wait 2
back
wait 4
shot after
sh pm grant io.github.skolebot.tvhome android.permission.READ_TV_LISTINGS
sh settings put secure enabled_accessibility_services io.github.skolebot.tvhome/io.github.skolebot.tvhome.Button; settings put secure accessibility_enabled 1
wait 5
shot H1
right
wait 4
shot H2
left
wait 3
up
wait 2
shot H3
ok
wait 14
shot H4
home
wait 3
shot H5
twice
wait 3
shot H6
right
wait 2
shot H7
back
wait 2
menu
wait 2
shot H8
back
sh dumpsys activity activities | grep -i "mResumedActivity"
sh dumpsys meminfo io.github.skolebot.tvhome | grep -E "TOTAL PSS"
"""
