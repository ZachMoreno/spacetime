# Identity: one person, many devices

A design, being built in the [order below](#order-of-work). Step 1 is in
`crates/spacetime-identity`, and in the app under Your devices.

## What it has to do

- You are one person on every device you own, under one handle.
- No account is needed to record. An identity is made the first time you link a
  device, add a friend or claim a handle, and never before.
- Losing a device doesn't lose you your identity, and a stolen one can be cut off.

## The pieces

**Recovery code.** Twelve words, shown once when the identity is made. They are
the master key. Your permanent id is its public half. The app doesn't keep the
words, so a stolen phone doesn't contain them.

**Device keys.** Each device makes its own key, which never leaves it.

**Device list.** A small signed note: "these devices are me." The master key signs
the first one. After that any device on the list can sign the next.

Friends and handles point to your permanent id, never to a device.

## Adding a device

1. The new device shows a QR code and a short code.
2. You scan or type it on a device that is already yours.
3. Both show the same six digits. You confirm on both. If only the old one asked,
   someone in between could make the new device theirs before you answered.
4. The old one signs a new list, and sends over your friends and profile.

## Losing a device

- **You have another one:** remove the lost device there. Friends stop accepting
  it once they get the new list, which is when one of your devices next reaches them.
- **It was your only one:** enter the twelve words on a new device. That signs a
  fresh list that beats every earlier one.
- **Someone has it and is removing your other devices:** the same twelve words win.
- **No device and no words:** the identity is gone. Nobody can restore it, us included.

If two devices change the list at the same moment, additions are combined and
removals win. A removal also lists the devices the removed one had added, so it
can't add more afterwards and claim it did so before.

Your devices tell each other directly, whenever two of them have Spacetime open. A
removed device is told that it was removed, and nothing else that's new. Those that
have heard stop listening to it, so a thief can't get them to remove each other.

After a recovery, devices that only know the old list can't find the new one. Link
them again.

## Friends, calls and knocking

- A friend is a permanent id plus their latest device list. Both sides must agree:
  one shows a code, the other enters it, and the first says yes to whoever it is.
- You are online when any of your devices has Spacetime open. Friends' apps keep a
  connection to each other, through a relay only, so they don't learn your network
  address by it. They do see your devices' names.
- Your devices share your friends. Recovery words alone don't bring them back:
  link a device that still has them.
- Removing a friend isn't announced to them. They see you as offline.
- Calling starts a normal session, or uses the one you host, and sends its code to
  all of the friend's open devices. The first to answer stops the others ringing.
  They don't need to knock: the host invited them.
- An Android phone rings even while Spacetime is closed. Only Google can wake one,
  so the caller's app gives a sealed ring to a small function of ours (`relay/`),
  which hands it to Google. It keeps nothing, and neither can read who is calling.
  Google does see that the phone was rung, and the caller's network address.
  iPhones only ring while Spacetime is open, for now.
- Sessions keep using a fresh key each time.
- A friend who knocks proves who they are, so the host sees a confirmed name rather
  than whatever was typed. Whoever knocks can't tell whose session it is, so their
  app sends one mark for each of their friends' devices, padded with noise. Only
  the two devices a mark is between can make or recognize it, so a stranger who
  hosts learns nothing, and can't use it to pass for someone elsewhere. The host's
  app also points out someone who goes by a friend's name without the proof.
- Not built yet: your phone can join your own session as a second camera, with its
  microphone and speaker off. It appears as you.

## What moves between your devices

Friends, profile, Top 8 and the device list, directly and only while both are open.
Recordings stay on the device that made them.

## Handles

The directory is a Firebase project: one record per handle in Firestore, reached
only through a Cloud Function. The app needs no Firebase login or SDK. A record is
the handle, your permanent id, your signed device list and your signature. The
directory has no key, so it can't forge one.

**Nobody can test which handles exist.** There is no lookup. All you can do with
someone's handle is send a friend request to it:

1. You enter `@zach`. The app always says the same thing: "If that's someone's
   handle, they'll get your request." The function answers alike, and takes as
   long, whether or not the handle exists.
2. The request waits in the directory, sealed so only Zach's devices can read it.
   It is deleted once collected, or after 30 days.
3. Only if Zach accepts do you get their id and devices. If they decline or ignore
   it, you hear nothing, which is also what you'd hear if there were no Zach.

**What can't be hidden:** claiming a handle has to say when it is taken. So
claiming is made a poor way to test: one handle per identity, a few attempts a day
per network address, and the same "not available" for taken, reserved and blocked
names. Someone patient can still learn about a handful.

Requests are limited per sender and per network address, and can be blocked.
Friends can also skip handles altogether, with a QR code or link you give them.

The function does see who asks whom at the moment a request is sent. It shouldn't
log it. Google sees the network address of whoever claims or asks.

## Your profile is a page

Built. It's under Friends, as Your page. A profile is two files on
your devices, in `identity/page` where the app keeps its data:

- **`profile.json`**: picture, status, a few words about you, links, your Top 8, and
  who sees it. Your name is the one friends already know.
- **`profile.html`**: how your page looks. It's yours to change however you like,
  with HTML and CSS. `{{name}}`, `{{picture}}`, `{{status}}`, `{{about}}`,
  `{{links}}` and `{{top8}}` are filled in. Until you choose something
  else there is no such file, and everyone sees the page that comes with the app.

Everyone starts with a good-looking page and never has to see the HTML. Two other
starting points come with the app. Whoever wants to can edit the file, in the app or
in their own editor, with the page updating as they save.

A friend's page is somebody else's code showing in your app, so it is boxed in:

- No scripts. HTML and CSS only, which includes animations. The frame's own rules
  forbid every script, and whatever could hold one is taken out before it's shown.
- No network. Pictures and fonts are inside the file. Otherwise a page could tell
  its owner who opened it, when, and from which address. That includes looking up
  where a link leads before anyone presses it, so links have no address in the page.
- It can't reach the app, your files, camera or microphone.
- Links open in your browser, after showing where they lead.
- The app draws the bar with the name, outside the page, so a page can't pass for
  someone else's or for the app itself.
- At most 2 MB, and 512 KB for the picture. Sound plays only if you press play.

Both files count as one, which says when it was last changed, and the latest wins on
all your devices. They aren't signed: a page only ever comes straight from one of the
person's own devices, over a connection that proves which device it is.

## Who sees your profile

Your devices hold your profile and send it straight to whoever may see it. It is
never stored in the directory.

| Setting | Who sees it |
| --- | --- |
| Only me | Nobody else. Friends see your name and handle. |
| Friends (to begin with) | People you've approved. |
| Friends and people I ask (with handles) | Also whoever you send a friend request to, so they know who's asking. |

Your Top 8 has its own switch: friends, or only me. It begins as friends. Online status
will have one too.

There is no "everyone". A profile anyone could open would show which handles exist.

Being in someone's Top 8 shows their friends your name, so you can choose not to
appear in other people's. The setting follows you to all your devices, and friends'
apps take you off the next time they hear from you. Friends on a version that can't
ask you yet aren't shown either.

A Top 8 is sent as names, each with a code made from who the two people are. Your
friends' apps recognize the people they know by it, and show them with the picture
and page they already have. To anyone else it's a name and nothing more, so nobody's
picture or identity goes further than they sent it themself.

Making a setting stricter stops new copies at once. Friends' apps let go of theirs the
next time they hear from you, but that can't take back what a friend has seen.

## Recovering with only the twelve words

You get back your id and handle, but not your friends list, which lived on the
lost devices. Friends can find your new device again, by asking the directory for
the latest device list of your permanent id. That id can't be guessed, and only
friends have it. Without a handle, friends have to be added again.

## To check before building

- What someone who knows a device's public id can learn from it, such as whether
  it is online or its network address. Only friends should ever have it. Between your
  own devices, everything goes through a relay, so an id shows whether that device is
  online and which relay it uses, and never its address. Calls between friends will
  need another answer.
- Where each system keeps the device key. For now it's in a file only you can read,
  everywhere. The system keychain would be better where there is one.

## Order of work

1. Keys, twelve words, device list, and linking two devices.
2. Friends, online status, calling.
3. Profile page and Top 8.
4. Handles and the directory, with blocking, request limits, reserved names and
   rules on impersonation.
