STEPS = """
start
wait 9
ok
wait 5
shot home
down
wait 2
shot row
ok
wait 16
up
wait 2
shot buttons
up
wait 1
shot top
ok
wait 2
shot words
back
wait 1
down down
wait 1
right right right
wait 1
shot scrub
ok
wait 3
back
wait 1
shot film
sh pm grant io.github.skolebot.tvhome android.permission.READ_TV_LISTINGS
sh settings put secure enabled_accessibility_services io.github.skolebot.tvhome/io.github.skolebot.tvhome.Button; settings put secure accessibility_enabled 1
wait 6
shot H1
ok
wait 5
once
wait 4
right
sh am start -a android.settings.SETTINGS
wait 4
once
wait 4
shot H2
twice
wait 4
shot H3
right
wait 2
shot H4
up
wait 2
shot H5
back
wait 2
long
wait 2
shot H6
once
wait 2
shot H7
sh top -b -n 1 -d 3 | head -12
"""
