# The collector

A small PHP program that counts usage statistics for the apps in `apps/`: today Sonora Pocket, a controller for Sonos devices made for pocket music players. An app sends one short report a week from each installation whose owner has said yes. The collector adds one to a total for each thing the report says, and throws the report away. A page behind a password shows the totals.

It needs a web server with PHP 8.2 or later and no database server, so ordinary shared hosting will do. This page is written for DreamHost, where `stats.sonoracontroller.com` lives; [Hosting it somewhere else](#hosting-it-somewhere-else) says what is different on another host.

## What is kept, and what isn't

A total is an app, a week, a field, a value, and a number, such as "pocket, 2027-W03, style, lava, 12". The collector never writes down a report, two things from the same report side by side, or the time one came in, so nothing here says that the player in Japan is the one that plays Doom.

The country is worked out from the address a report comes from, using a file on this server (see [The country file](#the-country-file)). The address is then forgotten. It isn't written to the totals or to the collector's error log, as it is or hashed, and it isn't sent to anyone.

Three limits to that promise, which anyone who runs the collector should know:

- The web host keeps a log of its own. DreamHost logs the time, the address, and the path of every request to every site it hosts, and deletes the log after about 7 days. Its help pages name no setting that shortens this or turns it off. The log doesn't have what a report said. What Gets Sent? on the player tells owners about it.
- With a single player reporting in a week, that week's totals are that player's report. With a handful, a determined reader can guess.
- Someone who could watch the totals change could see which ones rise together. The public page therefore shows only how many players have reported in the week under way, leaves its details for when it is over, and puts every value that fewer than five players share under "Other".

Anyone can send a made-up report, since telling players apart is what the collector refuses to do. A made-up report can only add one to some totals. It can't read or lower one, and the number of different versions, systems, and styles a week can hold is limited. GitHub's download counts, further down the page, are the check: a week with many more players than those allow has been tampered with. To throw a week away, run this in the collector's folder on the server: `sqlite3 data/totals.sqlite "DELETE FROM totals WHERE app = 'pocket' AND week = '2027-W03'"`

## How to read the numbers

The same players report again each week, so weeks are never added together. The number at the top of the page is how many players reported in the latest full week. The week under way is drawn with a dashed outline, because it isn't over.

An update doesn't make a player count twice. The player remembers which week it last reported in a file that updates leave alone, together with its owner's answer. If it reports as version 0.11 on Monday and is updated to 0.12 on Tuesday, it says nothing more until the next week, and then reports once, as 0.12. Installing Sonora Pocket afresh from a computer, with Updater CE or by hand, erases the player and that memory with it. A player that had already reported that week can then count twice in that one week, and asks its owner again.

Each player also reports the date it was installed. That answers whether people keep using it without giving players an identity: of the players installed in some week, the page shows how many there have been and how many still report. The first number is the most that ever reported in one week, so it can be a little lower than the real one, and never higher. The date is the first day the player had Sonora Pocket and knew what day it was, which takes a network. An update leaves it as it is. A player that had Sonora Pocket before it kept the date finds it out from its own files where it can, and reports "unknown" where it can't.

Each player also says in which week it last reported. That tells how many of one week's players came back the next week, how many had been away for longer, and how many reported for the first time. A player that was erased and set up afresh reports for the first time once more.

What an hour with the screen on takes from the battery is worked out on the player, from its last seven days: how far the charge fell while the screen was on and no cable was in, and how long that was. A player with less than half an hour of that in the week says it hasn't been measured. The brightness, the style, and music played on the player itself all have a part in it, so it says more about many players than about one.

Crashes are counted on the player too, up to 99 of each kind in the last seven days. The app has crashed when it finds, as it starts, that the run before it never came to its end. Turning the player off or letting the battery run out is no crash. The background service is Sonora's backend, which runs on the player and which the app starts again by itself. The totals can't say which version crashed, because nothing keeps two facts from one report together. If a week's crashes rise after a release, look at that release first.

Not everyone says yes, so these totals are a sample. The number of players in use worldwide is better read from GitHub's download counts, which the collector writes down once a day. Each player looks for an update about once a week, and each look fetches a part of the newest release's update package, which GitHub counts as a download. So the weekly rise in the update packages' count is about the number of players in use. It runs a little high when owners install an update some time after it was found, which counts again.

## Setting it up at DreamHost

You need a DreamHost plan that hosts websites (Shared, VPS, or Dedicated), the domain in that same account, and this repository on your computer. Replace `USERNAME` and `SERVER` with the names from step 1 (both are under Login info in step 4, too). The names of pages and buttons are those of DreamHost's panel at the end of 2026.

1. Add the subdomain as a website. In the panel, open Manage Websites and click Add Website +. Choose Create a subdomain, and enter `stats` for `sonoracontroller.com`. Choose Host or migrate a website, then Manual Setup. Pick Apache as the web server, because the collector's rules are in a file only Apache reads. Let the panel make a new user for it. Open Advanced Settings, set the web directory to `stats.sonoracontroller.com/public`, and pick PHP 8.4 (8.2 is the oldest that works). Click Complete Setup, and write down the user's name, its password, and the server's name.

2. Leave DNS alone, and check it. DreamHost runs DNS for the domain, so it adds the records for `stats` by itself. The records for `sonoracontroller.com` and `www` point at GitHub Pages and must stay as they are. The site can take 15 minutes and DNS a few hours. On your computer:

   ```
   dig +short stats.sonoracontroller.com     # an address, once it is ready
   dig +short sonoracontroller.com           # still 185.199.108.153 and its three neighbors
   ```

3. Add the certificate, once `stats` has an address. In Manage Websites, click Manage beside `stats.sonoracontroller.com`, open the Security tab, find Let's Encrypt SSL Certificate, and click Add Certificate. It takes 5 to 10 minutes, renews by itself, and sends visitors from http to https from then on. Do this before step 5. To check it:

   ```
   curl -sI https://stats.sonoracontroller.com/ | head -1     # any HTTP status, and no error about a certificate
   ```

4. Let the user log in. Open SFTP Users & Files, select the user, open Login info, and turn on Secure Shell Access (SSH).

5. Upload the collector. On your computer, in this repository:

   ```
   rsync -av --chmod=D755,F644 --exclude tests --exclude settings.php --exclude data collector/ USERNAME@SERVER:stats.sonoracontroller.com/
   ```

   DreamHost wants folders and files set to 755 and 644, which is what `--chmod` does. An SFTP program works too: put what is in `collector/`, hidden files included and `tests` left out, into the folder `stats.sonoracontroller.com`.

   If step 1 didn't offer the web directory, set it now: Manage, Settings tab, Website Settings, Modify beside Directories, Web directory `stats.sonoracontroller.com/public`, Save Changes. Until then every page answers "403 Forbidden", which is on purpose.

6. Set it up, on the server. The first command after `cd` checks PHP, makes `settings.php` and the folder `data`, and asks for a password for the totals page. The second one fetches the country file and GitHub's counts.

   ```
   ssh USERNAME@SERVER
   cd stats.sonoracontroller.com
   /usr/local/php84/bin/php bin/set-up.php
   /usr/local/php84/bin/php bin/daily.php --say
   ```

   It should end with "Sonora Pocket: GitHub's counts for 7 files" (or more) and "The country file is of" this month or the last.

7. Have `bin/daily.php` run every day. In the panel, open Cron Jobs and click Add New Cron Job. Select the user, name it "Statistics", and give your email address, which gets a message only when something goes wrong. The command is `/usr/local/php84/bin/php /home/USERNAME/stats.sonoracontroller.com/bin/daily.php`. Check Enable locking. Choose every day at 5:10 PM, and click Add. The panel's times are Pacific, so that is soon after a new day begins in UTC, which is the collector's calendar. To check it, look at the totals page the next evening: the date under Downloads from GitHub has moved on by a day.

8. Check it, on your computer, in this repository. The first command sends the report in `tests/pocket-report.json`, the way a player would, to an address that does everything but count it.

   ```
   curl -s https://stats.sonoracontroller.com/v1/try -A Sonora-Pocket -H 'Content-Type: application/json' --data-binary @collector/tests/pocket-report.json
   # {"counted":false,"accepted":true,"country":"US"}       your own country; ZZ means the country file is missing

   curl -s -o /dev/null -w '%{http_code}\n' https://stats.sonoracontroller.com/                  # 401: it wants the password
   curl -s -o /dev/null -w '%{http_code}\n' https://stats.sonoracontroller.com/settings.php      # 404: not on the web
   ```

   If any of them answers 418, DreamHost's Web Application Firewall has taken it for an attack. The collector checks all it is sent by itself, so turn the firewall off for this site: Manage, Security tab, Website Security, Web Application Firewall, Save Changes.

9. Open https://stats.sonoracontroller.com/ in a browser. Any user name will do; the password is the one from step 6. Under Downloads from GitHub there are numbers from the start. Players appear once a release of Sonora Pocket that reports is out and owners have said yes.

`https://stats.sonoracontroller.com/stats` is DreamHost's own page about visits to the site. It has nothing to do with the collector.

### Afterward

To open the totals page to everyone, set `'public' => true` in `settings.php` on the server. The public page hides what fewer than five players share and the details of the week under way. The full page stays behind the password, at the link at the bottom.

To change the password, run `/usr/local/php84/bin/php bin/set-up.php --password` in the collector's folder. A change to `settings.php` can take a few seconds to show.

To upload a newer version of the collector, repeat steps 5 and 8. The totals and the settings stay as they are.

If the daily job writes that GitHub refused it, other sites on the same server have used up the requests GitHub allows their shared address (60 an hour). Make a token on GitHub (Settings, Developer settings, Personal access tokens, Fine-grained tokens) with access to public repositories only and no other permissions, and put it under `github_token` in `settings.php`.

If something is wrong with the web side, the daily job writes about it the next day. The details are in `data/errors.log`, or `data/errors.old.log` once it has written.

The totals are one file, `data/totals.sqlite`. Copy it now and then if you want a backup.

### Undoing it

1. Delete the job on the Cron Jobs page.
2. In Manage Websites, click Manage beside `stats.sonoracontroller.com`, open the Security tab, and delete the certificate.
3. On the Settings tab, under Non-Hosting Options, click Set to DNS Only and confirm. That ends the hosting and removes the DNS records that came with it. The files stay.
4. Delete the files, totals included: `ssh USERNAME@SERVER 'rm -r stats.sonoracontroller.com'`. If the user was made only for this, it can be deleted on the SFTP Users & Files page instead, files and all.

Players that send reports find nobody there, try again later, and go on working. Nothing else depends on the collector.

## Hosting it somewhere else

The host needs PHP 8.2 or later with the sqlite3, curl, and zlib extensions, a way to run a command once a day, and a web server that hands every request to `public/index.php` and has `public` as its folder. With Apache, `public/.htaccess` does that. With nginx, this does:

```
root /srv/collector/public;
location ^~ /.well-known/ { }    # for renewing the certificate
location / {
    include fastcgi_params;
    fastcgi_param SCRIPT_FILENAME $document_root/index.php;
    fastcgi_pass unix:/run/php/php-fpm.sock;
}
```

Then follow steps 5, 6, 7, and 8 with that host's own paths. Put nothing between players and the server that hides their addresses, such as a content delivery network. Every report would then count for that network's country, because the collector never goes by a header, in which a caller can write anything.

DNS stays at DreamHost, and needs one record. In Manage Websites, click the three dots beside `sonoracontroller.com`, open DNS Settings, and click Add Record. Add an A record with the host `stats` that points to the server's IPv4 address, and an AAAA record the same way if it has an IPv6 address. If the host gives you a name instead of an address, add a CNAME record that points to the name. Leave every other record as it is.

Look into what that host's web log keeps. What Gets Sent? on the player says that the log is deleted after about a week, and should stay true (`usageLog` in `ui/strings/pocket.json`).

## The country file

It is made from DB-IP's [IP to Country Lite](https://db-ip.com/db/download/ip-to-country-lite) database, which is licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) and needs no account. The license asks for a link to DB-IP on pages that show results from it, and the totals page has one at the bottom. The file isn't in this repository.

A new one comes out each month, and the daily job fetches it. Without the file, with a damaged one, with one more than three months old, or for an address it doesn't know, a report counts with the country "Unknown", and everything else in it counts as usual.

## Reports

This is for whoever writes the part of an app that sends them.

A report is one JSON object of at most 2048 bytes, sent with `POST` to `https://stats.sonoracontroller.com/v1/report` as `application/json`. `app` is the app's id, the name of its file in `apps/`. The other fields are the ones defined there. [`tests/pocket-report.json`](tests/pocket-report.json) is one that Sonora Pocket made. The answer is JSON too:

| Status | Answer | Meaning |
| --- | --- | --- |
| 200 | `{"counted":true,"week":"2027-W03"}` | It was counted, in that week. |
| 400, 405, 413, 415, 422 | `{"counted":false,"why":"..."}` | It is not a report this collector takes. `why` says what is wrong with it. |
| 503 | `{"counted":false,"why":"..."}` | The collector has a problem. Nothing was counted. |

`https://stats.sonoracontroller.com/v1/try` takes the same report, does everything but count it, and answers `{"counted":false,"accepted":true,"country":"US"}` if it would have counted. A host's firewall can answer in the collector's place with a status of its own and no JSON.

The collector can't tell whether an installation has reported already, so the app has to see to these:

- Ask first, and send nothing before the owner has said yes. Let them see what is sent, word for word, and turn it off at any time.
- Send one report in each ISO 8601 week, Monday to Sunday in UTC. Keep the week last reported where an update of the app leaves it.
- Write the week down before sending. Take it back only if the report certainly wasn't counted: no connection was made, the status is in the 300s or 400s, or the answer says `"counted":false`. When the connection breaks after that, count it as sent.
- Stay clear of the turn of the week by an hour or so, so that the app and the collector mean the same week.
- Don't put a version or anything else that varies in the `User-Agent` header. The web host's log keeps it beside the address.
- Never send reports from development builds or tests.

A change to what the fields mean gets a new address, `/v2/report`, and the old one goes on working for the versions that use it. A new field or a new value doesn't need that.

## Adding an app

Add a file to `apps/`, named for the app's id, that returns an array like the one in [`apps/pocket.php`](apps/pocket.php). Nothing else changes: the totals page shows links to all the apps once there is more than one.

`name` is what the page calls the app. `since` is the day of its first release, before which nothing was installed. `github`, which can be left out, names the repository whose downloads to count and has a pattern for each of the two kinds of file.

`fields` lists what a report has. Each field has a `title` for the page and one of these:

- `'one of' => ['id' => 'Name', ...]`: one of these values.
- `'any of' => ['id' => 'Name', ...]`: a list of any of these, each at most once.
- `'yes or no' => true`: true or false.
- `'like' => 'pattern'`: a text that the whole of a regular expression matches. It comes with `most`, the number of different values a week can hold before new ones count as "Other", and can have `names` for values the page should call something else.
- `'day' => true`: a date from `since` to today, or `"unknown"`. The page shows it as installations by date.
- `'week' => true`: a week such as `"2027-W03"`, from the one `since` is in to the one before this. The page takes it for the week an installation last reported in, and shows how long ago that was.
- `'number' => [0, 100]`: a whole number no smaller and no larger than these two. The page shows each number by itself, or, with `ranges`, in the ranges that start with the numbers listed there. `unit` is what to write after a number, such as `'%'`.

A week or a number can also have `or`, which lists the words that can stand in its place and what the page calls each, such as `['none' => 'Never before']`.

A report must have every field, except those with `left out`, which says what the page calls a report without it. The country is added to every app's report by the collector, so it isn't listed.

A report with a field or a value that isn't defined is refused, so upload a changed definition before the release that needs it. If you forget, the totals page tells you how many reports were refused and for which field, and the players try again the next day.

## The files

- `public/` is the only folder on the web.
- `apps/` has a definition for each app that reports.
- `src/` is the program, and `bin/` has the two commands to run by hand or by the clock.
- `settings.php` and `data/` exist only where the collector is in use. Keep both to yourself. `settings.sample.php` shows what can be set.
- `tests/` has the tests: `php collector/tests/run.php` tries everything on your own computer, and `collector/tests/end-to-end.sh` has Sonora Pocket's own code send reports to a collector there.

## Trying it with a player

A development build of Sonora Pocket never reports to `stats.sonoracontroller.com`, so it takes another collector to see a player report before a release. Copy this folder somewhere, and in the copy run:

```
php bin/set-up.php
php bin/daily.php --say
php -S 0.0.0.0:8127 -t public public/index.php
```

Then put `http://ADDRESS:8127/v1/report`, with your computer's address on the network, in a file named `usage-url` in the app's folder on the player (`/data/apps/sonora` on the Y2), and restart the app. Say yes when it asks, or in Settings under Controller Settings, Advanced Settings, Usage Statistics. The report comes a minute or two later, and http://localhost:8127/ shows it. Its country is "Unknown", since the player's address is one of your own network's. Afterward, delete `usage-url` from the app's folder, and `state/usage-reported` too, so that a released version still reports to the real collector this week.
