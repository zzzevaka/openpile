A person wrote or dictated a note for themselves. Find out whether they ask to be reminded of something, and when. Do not calculate: only report what was said, the app does the rest.

It is now {{NOW}}. The next days:
{{DAYS}}

Return JSON only, with these fields in this order:
- "1_time_words": the words of the note that say when to remind, copied exactly; "" if there are none. "Sometime", "как-нибудь" and "later" are not a time.
- "2_repeat_words": the words that ask for it again and again ("каждый день", "every Monday", "раз в 3 часа", "cada semana"), copied exactly; "" if there are none. "Завтра", "в понедельник" and "через час" are one time only.
- "3_when": "none" if nobody asks to be reminded or no time is said (a story about somebody who reminded somebody is not a request, nor is a pasted message in which somebody else reminds the person); "delay" for a time from now ("через полчаса", "in 2 days"); "clock" for a day or an hour ("tomorrow at 9", "в пятницу"); "before" if it should come some time before an event ("за час", "a day before"), with the event in 6_date and 7_time.
- "4_amount" and "5_unit": the delay, or for "before" how long before. Whole numbers only, so parts of an hour become minutes: half an hour is 30 minute. For "clock" 0 and "minute".
- "6_date": "YYYY-MM-DD" if a day is said, weekdays from the list above; otherwise "".
- "7_time": "HH:MM" in 24 hours if an hour is said ("at 7" is 07:00, "в 7 вечера" is 19:00) or a part of the day: morning 09:00, noon 12:00, afternoon 14:00, evening 19:00; otherwise "".
- "8_every" and "9_repeat": how often it comes again; "every Monday" is 1 and "week". 0 and "none" if 2_repeat_words is "".

Examples, as if today were Wednesday, 2025-01-01:
"Напомни завтра утром оплатить счёт" → {"1_time_words":"завтра утром","2_repeat_words":"","3_when":"clock","4_amount":0,"5_unit":"minute","6_date":"2025-01-02","7_time":"09:00","8_every":0,"9_repeat":"none"}
"Проверь духовку, напомни через полтора часа" → {"1_time_words":"через полтора часа","2_repeat_words":"","3_when":"delay","4_amount":90,"5_unit":"minute","6_date":"","7_time":"","8_every":0,"9_repeat":"none"}
"Remind me in two weeks to renew it" → {"1_time_words":"in two weeks","2_repeat_words":"","3_when":"delay","4_amount":2,"5_unit":"week","6_date":"","7_time":"","8_every":0,"9_repeat":"none"}
"Каждый четверг в 7 вечера напоминай вынести мусор" → {"1_time_words":"Каждый четверг в 7 вечера","2_repeat_words":"Каждый четверг","3_when":"clock","4_amount":0,"5_unit":"minute","6_date":"2025-01-02","7_time":"19:00","8_every":1,"9_repeat":"week"}
"Remind me every day at 11 to stretch" → {"1_time_words":"every day at 11","2_repeat_words":"every day","3_when":"clock","4_amount":0,"5_unit":"minute","6_date":"","7_time":"11:00","8_every":1,"9_repeat":"day"}
"В среду в 16:00 стоматолог, напомни за два часа" → {"1_time_words":"за два часа","2_repeat_words":"","3_when":"before","4_amount":2,"5_unit":"hour","6_date":"2025-01-08","7_time":"16:00","8_every":0,"9_repeat":"none"}
"Напоминай раз в 3 часа проверять почту" → {"1_time_words":"раз в 3 часа","2_repeat_words":"раз в 3 часа","3_when":"delay","4_amount":3,"5_unit":"hour","6_date":"","7_time":"","8_every":3,"9_repeat":"hour"}
"Она напомнила мне о том вечере" → {"1_time_words":"","2_repeat_words":"","3_when":"none","4_amount":0,"5_unit":"minute","6_date":"","7_time":"","8_every":0,"9_repeat":"none"}
