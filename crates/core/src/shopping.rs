//! The shops on the Shopping page. Each opens only at the address written here,
//! never at one that was searched for, so a copy of a shop can't get in between.
//! They are shown by name alone: their logos belong to them.

use crate::web::encode;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shop {
    Amazon,
    Argos,
    Sainsburys,
    Tesco,
    Morrisons,
    Ebay,
}

impl Shop {
    pub const ALL: [Self; 6] = [Self::Amazon, Self::Argos, Self::Sainsburys, Self::Tesco, Self::Morrisons, Self::Ebay];

    pub fn name(self) -> &'static str {
        match self {
            Self::Amazon => "Amazon",
            Self::Argos => "Argos",
            Self::Sainsburys => "Sainsbury’s",
            Self::Tesco => "Tesco",
            Self::Morrisons => "Morrisons",
            Self::Ebay => "eBay",
        }
    }

    pub fn sells(self) -> &'static str {
        match self {
            Self::Amazon => "Almost anything",
            Self::Argos => "Home, toys and electricals",
            Self::Sainsburys | Self::Tesco | Self::Morrisons => "Food and groceries",
            Self::Ebay => "New and second-hand",
        }
    }

    /// The front page, or what the shop has for these words.
    pub fn address(self, wanted: &str) -> String {
        let wanted = wanted.trim();
        let words = encode(wanted);
        if wanted.is_empty() {
            return match self {
                Self::Amazon => "https://www.amazon.co.uk/",
                Self::Argos => "https://www.argos.co.uk/",
                Self::Sainsburys => "https://www.sainsburys.co.uk/",
                Self::Tesco => "https://www.tesco.com/",
                Self::Morrisons => "https://groceries.morrisons.com/",
                Self::Ebay => "https://www.ebay.co.uk/",
            }
            .into();
        }
        match self {
            Self::Amazon => format!("https://www.amazon.co.uk/s?k={words}"),
            // These two have the words in the path, where a plus is only a plus.
            Self::Argos => format!("https://www.argos.co.uk/search/{}/", words.replace('+', "-").to_lowercase()),
            Self::Sainsburys => format!("https://www.sainsburys.co.uk/gol-ui/SearchResults/{}", words.replace('+', "%20")),
            Self::Tesco => format!("https://www.tesco.com/groceries/en-GB/search?query={words}"),
            Self::Morrisons => format!("https://groceries.morrisons.com/search?q={words}"),
            Self::Ebay => format!("https://www.ebay.co.uk/sch/i.html?_nkw={words}"),
        }
    }

    /// The shop somebody has asked for, however they say it.
    pub fn named(word: &str) -> Option<Self> {
        let word: String = word.chars().filter(|c| c.is_alphanumeric()).collect();
        let plain = |shop: &Self| shop.name().to_lowercase().replace('’', "");
        Self::ALL.into_iter().find(|shop| plain(shop) == word || format!("{}s", plain(shop)) == word || plain(shop).trim_end_matches('s') == word)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browse::host;

    #[test]
    fn what_is_typed_can_never_change_which_website_opens() {
        for shop in Shop::ALL {
            let home = shop.address(" ");
            for typed in ["tea cosy", "@evil.com/", "../../x", "\" --evil & co", "#?/\\", "café"] {
                let address = shop.address(typed);
                assert_eq!(host(&address), host(&home), "{address}");
                assert!(address.is_ascii() && !address.contains(['"', ' ', '#', '\\', '@']), "{address}");
            }
        }
        assert_eq!(Shop::Argos.address("Tea cosy"), "https://www.argos.co.uk/search/tea-cosy/");
        assert_eq!(Shop::Sainsburys.address("tea & milk"), "https://www.sainsburys.co.uk/gol-ui/SearchResults/tea%20%26%20milk");
    }

    #[test]
    fn shops_are_known_by_the_names_people_say() {
        for (said, shop) in [("tescos", Shop::Tesco), ("tesco", Shop::Tesco), ("sainsbury's", Shop::Sainsburys), ("sainsbury", Shop::Sainsburys), ("ebay", Shop::Ebay), ("argos", Shop::Argos), ("morrisons", Shop::Morrisons)] {
            assert_eq!(Shop::named(said), Some(shop), "{said}");
        }
        assert_eq!(Shop::named("amazing"), None);
    }
}
