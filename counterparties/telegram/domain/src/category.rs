// what a flea market sells, coarse on purpose: a post and an order are both read into these, so they meet
// on the same word; the item's own words make the match narrow
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Category {
    Furniture,
    HomeAppliances,
    Kitchen,
    HomeDecor,
    PhonesTablets,
    Computers,
    TvAudioPhoto,
    Gaming,
    BabyKids,
    Toys,
    ClothingShoes,
    BagsAccessories,
    BeautyHealth,
    SportsOutdoor,
    BicyclesScooters,
    Vehicles,
    VehicleParts,
    BooksHobbies,
    Pets,
    ToolsGarden,
    TicketsVouchers,
    Other,
}

impl Category {
    pub fn all() -> [Category; 22] {
        [
            Category::Furniture,
            Category::HomeAppliances,
            Category::Kitchen,
            Category::HomeDecor,
            Category::PhonesTablets,
            Category::Computers,
            Category::TvAudioPhoto,
            Category::Gaming,
            Category::BabyKids,
            Category::Toys,
            Category::ClothingShoes,
            Category::BagsAccessories,
            Category::BeautyHealth,
            Category::SportsOutdoor,
            Category::BicyclesScooters,
            Category::Vehicles,
            Category::VehicleParts,
            Category::BooksHobbies,
            Category::Pets,
            Category::ToolsGarden,
            Category::TicketsVouchers,
            Category::Other,
        ]
    }

    pub fn slug(self) -> &'static str {
        match self {
            Category::Furniture => "furniture",
            Category::HomeAppliances => "home-appliances",
            Category::Kitchen => "kitchen",
            Category::HomeDecor => "home-decor",
            Category::PhonesTablets => "phones-tablets",
            Category::Computers => "computers",
            Category::TvAudioPhoto => "tv-audio-photo",
            Category::Gaming => "gaming",
            Category::BabyKids => "baby-kids",
            Category::Toys => "toys",
            Category::ClothingShoes => "clothing-shoes",
            Category::BagsAccessories => "bags-accessories",
            Category::BeautyHealth => "beauty-health",
            Category::SportsOutdoor => "sports-outdoor",
            Category::BicyclesScooters => "bicycles-scooters",
            Category::Vehicles => "vehicles",
            Category::VehicleParts => "vehicle-parts",
            Category::BooksHobbies => "books-hobbies",
            Category::Pets => "pets",
            Category::ToolsGarden => "tools-garden",
            Category::TicketsVouchers => "tickets-vouchers",
            Category::Other => "other",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Category::Furniture => {
                "sofas, beds, mattresses, tables, chairs, wardrobes, shelves, desks, office chairs"
            }
            Category::HomeAppliances => {
                "fridges, washing machines, dryers, ovens, air conditioners, vacuum cleaners, coffee machines, fans, heaters"
            }
            Category::Kitchen => {
                "cookware, dishes, cutlery, blenders, kettles, small kitchen tools"
            }
            Category::HomeDecor => {
                "lamps, rugs, curtains, mirrors, plants, art, bedding, towels, storage boxes"
            }
            Category::PhonesTablets => {
                "phones, tablets, smartwatches, e-readers, and their cases and chargers"
            }
            Category::Computers => "laptops, desktops, monitors, printers, keyboards, mice, parts",
            Category::TvAudioPhoto => {
                "TVs, speakers, headphones, cameras, lenses, drones, projectors"
            }
            Category::Gaming => "game consoles, games, controllers, VR headsets",
            Category::BabyKids => {
                "strollers, car seats, cribs, high chairs, baby carriers, kids' furniture, bikes and clothes"
            }
            Category::Toys => "toys, board games, puzzles, LEGO",
            Category::ClothingShoes => "adults' clothes and shoes",
            Category::BagsAccessories => "bags, suitcases, watches, jewellery, sunglasses",
            Category::BeautyHealth => "cosmetics, perfume, hair tools, massagers, medical devices",
            Category::SportsOutdoor => {
                "gym equipment, treadmills, yoga, camping, swimming, rackets, golf, diving"
            }
            Category::BicyclesScooters => {
                "bicycles, e-scooters, kick scooters, skates, skateboards"
            }
            Category::Vehicles => "cars, motorbikes, boats, jet skis",
            Category::VehicleParts => "tyres, rims, car seats covers, car accessories and parts",
            Category::BooksHobbies => {
                "books, musical instruments, art and craft supplies, collectibles"
            }
            Category::Pets => "pet food, cages, aquariums, leashes, pet beds",
            Category::ToolsGarden => {
                "power tools, hand tools, ladders, garden furniture, barbecues, garden tools"
            }
            Category::TicketsVouchers => "tickets, vouchers, gift cards, memberships",
            Category::Other => "anything else for sale",
        }
    }

    pub fn with_slug(slug: &str) -> Option<Category> {
        Category::all().into_iter().find(|category| category.slug() == slug)
    }
}
