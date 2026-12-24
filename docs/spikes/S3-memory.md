# S3: Memory

Question: what is the largest model Jarvis can hold without iOS ending it? Known since 24 December from other people's phones (`../research/iphone/memory.md`): the limit is 3,376 MB, with the increased-memory-limit entitlement 6,144 MB, in front and behind another app alike; a free Apple ID gets the entitlement through Xcode, AltStore or iloader; the pages of a mapped model file do not count.

**The phone test answers** (`docs/PHONE-TEST.md`, Q6, Q24): the limit of your installation in front and behind another app, iOS's two limits for this iPhone, whether the entitlement is in the signature, and whether the installed model loads and works for ten minutes behind another app. When iOS ends Jarvis, the report says in which step and whether it was for memory or for processor time.

By hand, only what needs other apps or another installation:

| # | Do | Write down |
|---|---|---|
| 1 | Install the next larger model (Control > On-device model) and run the test again, until one does not load or Jarvis is ended | The last one that worked |
| 2 | With the model loaded (right after a task) use the camera for 30 photos, Maps, then a large game; ask for a task after each | Is Jarvis still there? How much longer does the first step take? |
| 3 | If you install in another way as well (Xcode, iloader): the test once per way | "limit" and "entitlement" in the report |

Pass: a named largest model that works through the ten minutes behind another app. If it falls below the 2B class, the paid account is worth its price (PLAN.md section 10).
