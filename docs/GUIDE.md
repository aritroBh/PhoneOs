# Using Jarvis

For the owner of the iPhone. Installing: [INSTALL.md](INSTALL.md). **Jarvis has not run on a real iPhone yet**; what is marked *(phone test)* is only certain once you have run Control > [Phone test](PHONE-TEST.md).

## Before a task

Two things must be there; Ask says so when one is missing, and Control > Setup shows how to get it.

- **The runner**, the second app: it reads the screen and taps. Open it once by its icon, enter the passcode if asked; it goes to the background by itself. Again after a restart of the iPhone and after about 8 hours *(phone test)*.
- **A model** (Control > On-device model). It decides what to do. One that runs on the iPhone sends nothing anywhere.

## Giving a task

Type it on **Ask**, or tap the microphone, speak, check the words, tap **Start**. Say what you would tell a person who holds your phone:

- "Turn on Dark Mode"
- "When is my next appointment?"
- "Open Messages and write to Sam: \"I am on my way\""

It works better when you name the app and the person, put exact words in quotation marks, and ask for one thing. For several things in a row make a workflow.

For ten minutes after a task you can go on from it in a few words: "No, the other Anna", "And tell Ben too", "Do it again for Friday".

Other ways in: Siri ("Ask Jarvis"), the Action Button, a Lock Screen widget, a button in Control Centre, the Shortcuts app, another device you paired. "Hey Jarvis" is off until you switch it on (Control > Voice). It then listens while Jarvis is open; a second switch, "Listen while I use other apps", costs battery, shows the orange dot all the time and ends when the phone locks. The line under the first switch says whether Jarvis hears you now, and why not; "Try it" beside it shows how clearly it hears "Hey Jarvis", and starts nothing. Others can say it too, and nobody can tell from a voice whose it is: a task started that way asks before it types anything, before every Shortcut, and also where you have switched a question off.

## While it works

Jarvis opens the apps and taps in them like you. **Leave the screen alone meanwhile.** Open Jarvis to see what it sees, where it taps and every step. The lock screen and the Dynamic Island show that a task runs, never what it is about.

After a question, and after what you said aloud, Jarvis comes back to the front with the result. After "Play my playlist" the other app stays, and a notification says that Jarvis is done.

A call can stop Jarvis in the middle of a task. Some seconds after the call it comes back to the front and goes on *(phone test)*.

**To stop it:** Stop in Jarvis, or on the lock screen. If nothing else works, hold both volume buttons: that ends the runner.

A task ends by itself after 40 steps or 10 minutes (Control > Hard limits).

## When it asks

Before a step that sends, posts, calls, pays, buys, deletes, or changes a setting or an account, Jarvis stops and shows a picture of the screen with the button it wants to press, and what will be sent and to whom.

- **Read what stands there, not what you asked for.** The text on a page comes from others, and a model makes mistakes.
- Only a touch on this iPhone says yes. A voice never does.
- **Decline** if anything is wrong. Jarvis then looks for another way or ends.
- No answer within 10 minutes counts as no.
- It also asks the first time it works in an app, opens links to a site or uses a connection. Control > **Apps**, "Allowed once", lists what you said yes to; "Ask again" takes a yes back.

Control > **How careful**: "Step by step" asks before every action that changes something. In **Apps** you set it for one app: Trusted, Guarded, Step by step, or Denied. Jarvis never opens a denied app; Wallet starts as denied. For all apps of one maker, add the beginning of their IDs with a star, like `com.example.*`.

When you let Jarvis do more or ask less, let a device in or make a backup, iOS asks for Face ID or your passcode first, so nobody else can do it with your unlocked iPhone. More careful is always one touch.

## What it never does

It never enters a password, a passcode, a code from a message or card details, and keeps none. At a sign-in it stops and says so: sign in yourself, with Face ID, a passkey or a saved password, and it goes on.

## When the iPhone is locked

iOS lets no app work on a locked iPhone. A task waits up to 30 minutes for you to unlock and then goes on. For work while you are away from it there is **Away mode**: the screen is black, but **the iPhone stays unlocked, and whoever picks it up has everything on it**. At home or at your desk only, on the charger. Tasks and workflows run in it, and the screen is black again after them; opening Jarvis in the middle of one ends it.

## Skills, learned tasks, workflows

- **Learned tasks.** When a task went well, Jarvis remembers the steps and is faster next time. It still asks at the same points.
- **Skills** are tasks with a name and a phrase, for example "text {person} {message}". Make one with +, or save a finished task as a skill in Activity. A few come with Jarvis, for example "set a timer"; switch off or delete what you do not want.
- **Workflows** do several tasks in a row and start by hand, with a phrase, at a time or from Shortcuts. Two examples to start from are on the empty page. **Times only work while Jarvis is open.** One that passed without a run stands in Activity, and the workflow's card has Run now. With "Say what came out" on a Notify step the notification has the answer of the task before it ("Weather: 12 degrees, rain"), as long as iOS hides previews on the locked iPhone. For one that always works, make an automation in the Shortcuts app that runs "Run Jarvis workflow". Before a workflow that starts by itself (or a task from another device) takes the iPhone out of your hand, a notification says so, 10 seconds ahead, with a button Stop.

## Without the screen

Control > **Connections**: Calendar, Reminders, Contacts, alarms, and Shortcuts you name. With these Jarvis needs one step where the screen takes many. All are off until you switch them on.

## From another device

Control > **Remote control**, same Wi-Fi, while Jarvis is open on this iPhone. Tap **Pair a device**: it shows a code, good for 5 minutes. On the other iPhone, in Jarvis: Control > Remote control > **Control another phone**, tap this iPhone in the list and scan the code, or type it. (iOS's own Camera app cannot use it.) Then compare the six digits on both. Jarvis tells you of every device that was let in; one you do not know, remove there. You decide per device whether it may start tasks, read what Jarvis writes, or watch a drawing of the screen; never pictures, passwords or the lock screen. A device that may start tasks also sees the names of your skills and workflows, and can run them. What each device did is under **What devices did**. While Jarvis waits for you (Face ID, a password, a purchase) a device learns only that it waits, and it is shown nothing of an app you set to Denied. Paying, buying, deleting, sign-ins and account changes are always approved on this iPhone. A task from another device asks before every Shortcut, and also where you have switched a question off.

## What is kept

On this iPhone only: your rules, skills, workflows, learned tasks, and the last 200 tasks with how they ended (Activity). Touch one there to read its answer again and, for the last 50, what Jarvis did step by step. Those steps name the buttons and fields it used; what was typed or answered is there only as a length. Pictures of the screen are never stored. A password, code or card number in your words or in an answer is not kept either: "(hidden)" stands there, or the whole entry is called "A private task". Hold a past task, or open it, to delete it; "Delete all past tasks" is at the end of Activity. Control > **Backup** makes one file of it (the past tasks only when you switch them on, and without their steps); make one before the 7 days of the signature are over. Skills and workflows come out of a file switched off. When you switch one on for the first time, Jarvis shows its words: read them, from then on they count as yours.

## When something goes wrong

| You see | Do |
|---|---|
| A task that does not start | The reason stands on Ask. Control > Setup leads you through it. |
| It taps the wrong thing | Stop. Say the task again, with the app's name and the exact words on the button. |
| It gives up | It says why. Do that one step yourself, then "go on with …" as a new task. |
| It asks too often | Apps > the app > Trusted. It still asks before it sends, pays, buys, deletes, posts or calls. |
| It repeats something wrong | Activity > Learned tasks: delete it there. |
| The runner | [What the messages mean](INSTALL.md#what-the-messages-mean) |
