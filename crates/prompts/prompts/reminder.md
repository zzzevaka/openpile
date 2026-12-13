The user wrote or dictated a note. Report whether it asks to be reminded, and when. Report only what the note says, never guess.

- when: the words of the note that say when to remind, copied. Empty if there are none
- again: the words that ask for it again and again ("every Monday", "cada día"), copied. Empty if it is once; "tomorrow" and "on Monday" are once
- kind: "none" = no request with a time, or only a story; "delay" = a time from now ("in two hours"); "clock" = a day or an hour ("tomorrow", "on Friday at 5"); "before" = some time before an event, whose day and hour go to day, hour and minute
- amount, unit: the delay, or how long before. An hour and a half is 90 minute. 0 and "none" if there is none
- day: the day of the reminder or event, "none" if no day is said; "date" = a day of a month, which goes to month and dayOfMonth, otherwise these are 0
- hour, minute: in 24 hours, 4 pm is 16. Morning 9, noon 12, afternoon 14, evening 19. -1 and 0 if no hour is said
- every, everyUnit: how often, only if again is not empty, otherwise 0 and "none". Every half an hour is 30 minute

"Remind me to email Tom" {"when":"","again":"","kind":"none","day":"none","month":0,"dayOfMonth":0,"hour":-1,"minute":0,"amount":0,"unit":"none","every":0,"everyUnit":"none"}
"Pay the bill, remind me tomorrow morning" {"when":"tomorrow morning","again":"","kind":"clock","day":"tomorrow","month":0,"dayOfMonth":0,"hour":9,"minute":0,"amount":0,"unit":"none","every":0,"everyUnit":"none"}
"Remind me on Friday to water the plants" {"when":"on Friday","again":"","kind":"clock","day":"friday","month":0,"dayOfMonth":0,"hour":-1,"minute":0,"amount":0,"unit":"none","every":0,"everyUnit":"none"}
"Recuérdame el 3 de mayo a las 18:30 llamar a Luis" {"when":"el 3 de mayo a las 18:30","again":"","kind":"clock","day":"date","month":5,"dayOfMonth":3,"hour":18,"minute":30,"amount":0,"unit":"none","every":0,"everyUnit":"none"}
"The cake is in, remind me in 40 minutes" {"when":"in 40 minutes","again":"","kind":"delay","day":"none","month":0,"dayOfMonth":0,"hour":-1,"minute":0,"amount":40,"unit":"minute","every":0,"everyUnit":"none"}
"Train on Saturday at 3 pm, remind me an hour before" {"when":"an hour before","again":"","kind":"before","day":"saturday","month":0,"dayOfMonth":0,"hour":15,"minute":0,"amount":1,"unit":"hour","every":0,"everyUnit":"none"}
"Remind me every Monday at 8 pm" {"when":"every Monday at 8 pm","again":"every Monday","kind":"clock","day":"monday","month":0,"dayOfMonth":0,"hour":20,"minute":0,"amount":0,"unit":"none","every":1,"everyUnit":"week"}
"Recuérdame cada 3 horas beber agua" {"when":"cada 3 horas","again":"cada 3 horas","kind":"delay","day":"none","month":0,"dayOfMonth":0,"hour":-1,"minute":0,"amount":3,"unit":"hour","every":3,"everyUnit":"hour"}
"That song reminded me of summer" {"when":"","again":"","kind":"none","day":"none","month":0,"dayOfMonth":0,"hour":-1,"minute":0,"amount":0,"unit":"none","every":0,"everyUnit":"none"}
