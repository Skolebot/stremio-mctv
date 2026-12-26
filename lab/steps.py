STEPS = """
start
wait 12
shot first
back
wait 3
shot home
down
wait 2
shot row
down right right
wait 2
shot posters
back ok
wait 1
up right right right
wait 2
shot library
left left left down down ok
wait 9
shot playing
up
wait 3
shot buttons
down ok
wait 2
shot words
down down down ok
wait 4
shot danish
back back
wait 3
shot film
right ok
wait 3
shot sources
back back
wait 2
shot end
sh dumpsys SurfaceFlinger --list | grep -i stremio
"""
