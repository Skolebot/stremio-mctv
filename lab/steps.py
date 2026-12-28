STEPS = """
sh setprop debug.stremiotv.log 1
sh pm grant io.github.skolebot.tvhome android.permission.READ_TV_LISTINGS
start
wait 9
ok
wait 22
shot c1
sh content query --uri content://android.media.tv/watch_next_program --projection title:type:watch_next_type:season_display_number:episode_display_number:last_playback_position_millis:duration_millis:last_engagement_time_utc_millis
down
wait 2
right
wait 1.5
shot c2
sh U=$(content query --uri content://android.media.tv/watch_next_program --projection intent_uri | head -1 | sed 's/.*intent_uri=//'); echo "$U"; am force-stop io.github.skolebot.stremiotv; sleep 2; am start -W "$U"
wait 20
shot c4
down
wait 2
shot c5
back
wait 1
back
wait 5
shot c6
homestart
wait 9
shot c7
down
wait 2.5
shot c8
right
wait 2
shot c9
sh dumpsys meminfo io.github.skolebot.stremiotv | grep -E "TOTAL PSS|Graphics|Native Heap|Java Heap|Code"
"""
