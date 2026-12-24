"""The made-up media library behind the Conduit demo.

Every title is a dog parody with a poster in demo/posters/. Each entry becomes one torrent on a
fake fetcher, one item in a fake Sonarr/Radarr, and one or two webhooks sent to Conduit.

Nothing here is real: hosts are 127.0.0.1, trackers use the reserved `.example` domain, and peer
addresses come from the documentation ranges (RFC 5737).
"""

import hashlib

# Ports the fake services listen on (all on 127.0.0.1).
PORTS = {
    "kennel": 19091,       # fake Transmission, the main fetcher
    "kennel4k": 19092,     # fake Transmission, the 4K zone's fetcher
    "sonarr": 18989,
    "radarr": 17878,
    "sonarr4k": 18990,
    "radarr4k": 17879,
    "plex": 32401,
    "plex4k": 32402,
}

TRACKERS = [
    "tracker.pawprint.example",
    "announce.barkbay.example",
    "tracker.kibble.example",
    "open.fetchtracker.example",
]

# Not in any library, so search offers to add them.
NEW_TITLES = {
    "radarr": [("The Dogfather", 1972, 9900001), ("Jurassic Bark", 1993, 9900002), ("Bark to the Future", 1985, 9900003)],
    "sonarr": [("Breaking Bark", 2008, 9900101), ("Game of Bones", 2011, 9900102)],
}

GROUPS = ["PUPPER", "WOOFHD", "KIBBLE", "BORKED", "SNOUT", "TAILWAG"]

# kind, title, year, poster file, zone (None = main library), state, extra
#   state: downloading | seeding | stalled | queued | stopped | unregistered | imported_old
MOVIES = [
    ("Paws", 1975, "paws", None, "seeding", {"genres": ["Thriller", "Adventure"], "rating": 8.1}),
    ("Silence of the Labs", 1991, "silence_of_the_labs", None, "seeding", {"genres": ["Crime", "Thriller"], "rating": 8.6}),
    ("The Bark Night", 2008, "the_bark_night", None, "downloading", {"genres": ["Action", "Crime"], "rating": 9.0}),
    ("Citizen Canine", 1941, "citizen_canine", None, "seeding", {"genres": ["Drama", "Mystery"], "rating": 8.3}),
    ("Poodle Fiction", 1994, "poodle_fiction", None, "downloading", {"genres": ["Crime", "Thriller"], "rating": 8.9}),
    ("Schindler's Leash", 1993, "schindlers_leash", None, "seeding", {"genres": ["Drama", "History"], "rating": 9.0}),
    ("Forrest Stump", 1994, "forrest_stump", None, "imported_old", {"genres": ["Comedy", "Drama"], "rating": 8.8}),
    ("Top Dog", 1986, "top_dog", None, "unregistered", {"genres": ["Action", "Drama"], "rating": 6.9}),
    ("Guardians of the Bark", 2014, "guardians_of_the_bark", None, "seeding", {"genres": ["Action", "Sci-Fi"], "rating": 8.0}),
    ("The Barkfast Club", 1985, "the_barkfast_club", None, "stalled", {"genres": ["Comedy", "Drama"], "rating": 7.8}),
    ("A Corgi's Life", 2019, "a_corgis_life", None, "queued", {"genres": ["Family", "Comedy"], "rating": 7.1}),
    ("A Beautiful Bark", 2001, "a_beautiful_bark", None, "seeding", {"genres": ["Biography", "Drama"], "rating": 8.2}),
    ("American Beauty (With a Bone)", 1999, "american_beauty", None, "seeding", {"genres": ["Drama"], "rating": 8.3}),
    ("No Country for Old Pugs", 2007, "no_country_for_old_pugs", None, "imported_old", {"genres": ["Crime", "Thriller"], "rating": 8.2}),
    ("The Wolf of Bark Street", 2013, "the_wofl_of_bark_street", None, "seeding", {"genres": ["Biography", "Comedy"], "rating": 8.2}),
    # The 4K zone
    ("Star Trek: The Wrath of Kennel", 1982, "star_trek", "4k", "downloading", {"genres": ["Sci-Fi", "Adventure"], "rating": 7.7}),
    ("The King's Chew Toy", 2010, "the_kings_chew_toy", "4k", "seeding", {"genres": ["Biography", "Drama"], "rating": 8.0}),
    ("Paws", 1975, "paws", "4k", "seeding", {"genres": ["Thriller", "Adventure"], "rating": 8.1}),
]

# title, year, poster, zone, [(season, episode, state)], extra
SERIES = [
    ("Barko Polo", 2014, "barko_polo", None,
     [(1, 1, "seeding"), (1, 2, "seeding"), (1, 3, "seeding"), (1, 4, "downloading"), (1, 5, "queued")],
     {"genres": ["Adventure", "Drama"], "rating": 8.0, "network": "Pawflix"}),
    ("Woof Street", 2021, "woof_street", None,
     [(2, 7, "seeding"), (2, 8, "downloading"), (3, 0, "season_pack")],
     {"genres": ["Drama"], "rating": 8.4, "network": "HBone"}),
    ("Lord of the Bones", 2022, "lord_of_the_bones", "4k",
     [(1, 1, "seeding"), (1, 2, "seeding"), (2, 1, "downloading")],
     {"genres": ["Fantasy", "Adventure"], "rating": 7.4, "network": "Prime Chew"}),
]

GiB = 1024 ** 3

OVERVIEWS = {
    "Paws": "A great white shark menaces a beach town, and only a stubborn retriever who refuses to stay out of the water can save the summer.",
    "Silence of the Labs": "A young trainee seeks the help of a brilliant, unsettling Labrador to catch a cat burglar who leaves no paw prints.",
    "The Bark Night": "When a grinning chaos agent unleashes mayhem on the city, a caped Rottweiler must decide how far a good boy will go.",
    "Citizen Canine": "A newspaper tycoon's final word, \"Rosebone\", sends a reporter digging through the life of the most powerful dog in America.",
    "Poodle Fiction": "Two hitdogs, a boxer and a briefcase full of treats cross paths in a twisty tale told out of order.",
    "Schindler's Leash": "A German Shepherd businessman risks everything to shelter more than a thousand strays.",
    "Forrest Stump": "A gentle mutt with a big heart runs, fetches and wags his way through three decades of history.",
    "Top Dog": "A cocky pilot pup and his wingman Goose learn that the need for speed comes with a price.",
    "Guardians of the Bark": "A ragtag crew of space strays, including a talking tree and a very angry raccoon, must save the galaxy.",
    "The Barkfast Club": "Five very different dogs spend a Saturday in obedience-school detention and discover they have more in common than kibble.",
    "A Corgi's Life": "A loyal corgi is reborn again and again, searching each lifetime for the human who first loved him.",
    "A Beautiful Bark": "A brilliant but troubled Border Collie changes mathematics forever while battling the voices in his head.",
    "American Beauty (With a Bone)": "A suburban Shih Tzu's comfortable life unravels after one bone too many. Look closer.",
    "No Country for Old Pugs": "A hunter finds a satchel of treats in the desert, and a relentless Doberman with a strange haircut follows the scent.",
    "The Wolf of Bark Street": "The true-ish story of a Beagle broker whose rise on Wall Street was built on treats, chaos and very bad decisions.",
    "Star Trek: The Wrath of Kennel": "Admiral James T. Pup faces an old enemy, the genetically engineered Doberman Khann, in a battle across the stars.",
    "The King's Chew Toy": "A royal Corgi with a stammer finds his voice with the help of an unconventional speech trainer.",
    "Barko Polo": "The journey is long, the silk is fine, and his bark is heard from East to West: a noble Bulldog crosses unknown lands to the court of the Great Khan.",
    "Woof Street": "A Beagle trader climbs from the mailroom to the top of the market. The trades are big, the collars are fine.",
    "Lord of the Bones": "Long before the great quest, elves, dwarves and one very determined Basset Hound fight to keep a dark power buried.",
}


def stable_int(text, lo, hi):
    h = int(hashlib.sha1(text.encode()).hexdigest()[:12], 16)
    return lo + h % (hi - lo + 1)


def info_hash(text):
    return hashlib.sha1(("demo:" + text).encode()).hexdigest()


def slug(title):
    keep = "".join(c if c.isalnum() or c == " " else "" for c in title.replace("&", "and"))
    return ".".join(keep.split())


def build():
    """Expand the tables above into one flat list of items, each with its torrent details."""
    items = []
    movie_ids = {"main": 100, "4k": 400}
    for title, year, poster, zone, state, extra in MOVIES:
        uhd = zone == "4k"
        key = "4k" if uhd else "main"
        movie_ids[key] += 1
        group = GROUPS[stable_int(title + str(uhd), 0, len(GROUPS) - 1)]
        if uhd:
            quality, res, size = "Bluray-2160p", "2160p.UHD.BluRay.REMUX.HDR.HEVC.TrueHD.Atmos.7.1", stable_int(title, 48, 78) * GiB
        else:
            quality, res, size = "Bluray-1080p", "1080p.BluRay.x264.DTS-HD.MA.5.1", stable_int(title, 9, 22) * GiB
        name = f"{slug(title)}.{year}.{res}-{group}"
        items.append({
            "app": "radarr", "kind": "movie", "zone": zone, "title": title, "year": year, "poster": poster,
            "state": state, "name": name, "hash": info_hash(name), "size": size, "quality": quality,
            "arr_id": movie_ids[key], "tmdb_id": 900000 + stable_int(title, 1, 99999),
            "imdb_id": f"tt9{stable_int(title, 100000, 999999)}", "runtime": stable_int(title, 92, 165),
            **extra,
        })
    series_ids = {"main": 200, "4k": 500}
    episode_id = 7000
    for title, year, poster, zone, episodes, extra in SERIES:
        uhd = zone == "4k"
        key = "4k" if uhd else "main"
        series_ids[key] += 1
        group = GROUPS[stable_int(title, 0, len(GROUPS) - 1)]
        for season, ep, state in episodes:
            episode_id += 1
            if state == "season_pack":
                name = f"{slug(title)}.S{season:02d}.1080p.WEB-DL.DDP5.1.H.264-{group}"
                eps = list(range(1, 9))
                size = 8 * stable_int(name, 2, 4) * GiB
                state = "downloading"
            else:
                res = "2160p.WEB-DL.DV.HDR.DDP5.1.Atmos.H.265" if uhd else "1080p.WEB-DL.DDP5.1.H.264"
                name = f"{slug(title)}.S{season:02d}E{ep:02d}.{res}-{group}"
                eps = [ep]
                size = stable_int(name, 14, 30) * GiB // 10 * (3 if uhd else 1)
            items.append({
                "app": "sonarr", "kind": "series", "zone": zone, "title": title, "year": year, "poster": poster,
                "state": state, "name": name, "hash": info_hash(name), "size": size,
                "quality": "WEBDL-2160p" if uhd else "WEBDL-1080p",
                "arr_id": series_ids[key], "season": season, "episodes": eps,
                "episode_ids": [episode_id * 10 + e for e in eps],
                "tvdb_id": 800000 + stable_int(title, 1, 99999),
                "imdb_id": f"tt8{stable_int(title, 100000, 999999)}", "runtime": 52,
                **extra,
            })
    return items


# A few torrents with no Arr record, the way real fetchers always have some.
EXTRA_TORRENTS = [
    ("Good.Boy.Training.Manual.2024.PDF-eBook", 0.18, "seeding"),
    ("Linux.Pup.OS.24.04.Desktop.amd64.iso", 5.9, "seeding"),
    ("Howl.Live.at.the.Dog.Park.2023.FLAC-24bit", 2.4, "seeding"),
    ("Open.Source.Kibble.Recipes.Collection", 0.7, "stopped"),
]
