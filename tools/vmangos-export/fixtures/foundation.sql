-- Test fixture for the dump reader, in mysqldump's format. Hand-written rows:
-- the column lists are cut down from the pinned dump's CREATE TABLEs, and the
-- values exercise the parser, the patch filter and the export stages. Spec 09 §13.
-- The two template tables end with the columns only the report reads, out of the
-- dump's order; the reader goes by name.
--
-- Table structure for table `migrations`, which the exporter does not read

DROP TABLE IF EXISTS `migrations`;
CREATE TABLE `migrations` (
  `id` varchar(255) NOT NULL DEFAULT '',
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8;

LOCK TABLES `migrations` WRITE;
INSERT INTO `migrations` VALUES ('20260913120518');
UNLOCK TABLES;

CREATE TABLE `creature_template` (
  `entry` int(10) unsigned NOT NULL DEFAULT '0',
  `patch` tinyint(3) unsigned NOT NULL DEFAULT '0',
  `name` varchar(100) NOT NULL DEFAULT '0',
  `subname` varchar(100) DEFAULT NULL,
  `level_min` tinyint(3) unsigned NOT NULL DEFAULT '1',
  `level_max` tinyint(3) unsigned NOT NULL DEFAULT '1',
  `display_id1` mediumint(8) unsigned NOT NULL DEFAULT '0',
  `display_id2` mediumint(8) unsigned NOT NULL DEFAULT '0',
  `display_id3` mediumint(8) unsigned NOT NULL DEFAULT '0',
  `display_id4` mediumint(8) unsigned NOT NULL DEFAULT '0',
  `display_scale1` float NOT NULL DEFAULT '0',
  `display_scale2` float NOT NULL DEFAULT '0',
  `display_scale3` float NOT NULL DEFAULT '0',
  `display_scale4` float NOT NULL DEFAULT '0',
  `type` tinyint(3) unsigned NOT NULL DEFAULT '0',
  `rank` tinyint(3) unsigned NOT NULL DEFAULT '0',
  `unit_class` tinyint(3) unsigned NOT NULL DEFAULT '0',
  `xp_multiplier` float NOT NULL DEFAULT '1',
  `health_multiplier` float NOT NULL DEFAULT '1',
  `mana_multiplier` float NOT NULL DEFAULT '1',
  `armor_multiplier` float NOT NULL DEFAULT '1',
  `damage_multiplier` float NOT NULL DEFAULT '1',
  `damage_school` tinyint(4) unsigned NOT NULL DEFAULT '0',
  `base_attack_time` int(10) unsigned NOT NULL DEFAULT '2000',
  `loot_id` mediumint(8) unsigned NOT NULL DEFAULT '0',
  `gold_min` mediumint(8) unsigned NOT NULL DEFAULT '0',
  `gold_max` mediumint(8) unsigned NOT NULL DEFAULT '0',
  `pickpocket_loot_id` int(10) unsigned NOT NULL DEFAULT '0',
  `skinning_loot_id` int(10) unsigned NOT NULL DEFAULT '0',
  `holy_res` smallint(5) NOT NULL DEFAULT '0',
  `fire_res` smallint(5) NOT NULL DEFAULT '0',
  `nature_res` smallint(5) NOT NULL DEFAULT '0',
  `frost_res` smallint(5) NOT NULL DEFAULT '0',
  `shadow_res` smallint(5) NOT NULL DEFAULT '0',
  `arcane_res` smallint(5) NOT NULL DEFAULT '0',
  `spell_list_id` int(10) unsigned NOT NULL DEFAULT '0',
  `auras` text DEFAULT NULL,
  `ai_name` varchar(64) NOT NULL DEFAULT '',
  `mechanic_immune_mask` int(10) unsigned NOT NULL DEFAULT '0',
  `school_immune_mask` int(10) unsigned NOT NULL DEFAULT '0',
  `immunity_flags` int(10) unsigned NOT NULL DEFAULT '0',
  `equipment_id` mediumint(8) unsigned NOT NULL DEFAULT '0',
  `script_name` varchar(64) NOT NULL DEFAULT '',
  KEY `idx_name` (`name`),
  PRIMARY KEY (`entry`,`patch`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8;

-- 11517: its patch 10 row differs from every other in level and display. 11518: its
-- first display is the second column, with a scale, and it casts. 642: no spawn, and
-- its name has an apostrophe. 11519: spawned, with no kit in fixtures/creature_kits.json.
INSERT INTO `creature_template` VALUES (11517,0,'Oggleflint',NULL,10,10,1,0,0,0,0,0,0,0,7,0,1,1,2.5,1,1,1.7,0,2000,11517,120,480,0,0,0,0,0,0,0,0,0,NULL,'',0,0,0,0,''),(11517,7,'Oggleflint',NULL,12,12,2,0,0,0,0,0,0,0,7,0,1,1,3.25,1,1,1.7,0,2000,11517,120,480,0,0,0,0,0,0,0,0,0,NULL,'',0,0,0,0,''),(11517,10,'Oggleflint','Rageclaw\'s \"Boss\"',16,16,11611,11612,0,0,0,0,0,0,7,1,1,2,3.75,1,1,1.7,0,2000,11517,120,480,101,102,0,10,0,0,0,0,5980,'12544 1785','EventAI',8405008,8,0,11517,'boss_fixture'),(11517,11,'Future Oggleflint',NULL,60,60,3,0,0,0,0,0,0,0,7,1,1,2,9,1,1,1.7,0,2000,11517,120,480,0,0,0,0,0,0,0,0,0,NULL,'',0,0,0,0,''),(11518,3,'Jergosh, (the) Invoker',NULL,15,16,0,11429,11430,0,0,1.5,0,0,7,1,8,1.33335,1.005,2,1,1.7,0,1500,11518,0,0,0,0,0,0,0,0,0,0,0,NULL,'',0,0,0,0,'');
INSERT INTO `creature_template` VALUES (11519,0,'Bazzalan',NULL,16,16,2007,0,0,0,0,0,0,0,7,1,1,2,1,1,1,1,0,2000,11519,0,0,0,0,0,0,0,0,0,0,0,NULL,'',0,0,0,0,''),(11520,12,'Only After Vanilla',NULL,1,1,1,0,0,0,0,0,0,0,7,0,1,1,1,1,1,1,0,2000,0,0,0,0,0,0,0,0,0,0,0,0,NULL,'',0,0,0,0,''),(642,0,'Sneed\'s Shredder',NULL,20,20,1269,0,0,0,1.25,0,0,0,9,0,1,2,1,1,1,1,0,2000,642,300,600,0,0,0,0,0,0,0,0,0,NULL,'',0,0,0,0,'');

CREATE TABLE `creature_classlevelstats` (
  `class` tinyint(3) unsigned NOT NULL,
  `level` tinyint(3) unsigned NOT NULL,
  `melee_damage` float NOT NULL DEFAULT '0',
  `health` int(11) NOT NULL DEFAULT '0',
  `mana` int(11) NOT NULL DEFAULT '0',
  `armor` int(11) NOT NULL DEFAULT '0',
  PRIMARY KEY (`class`,`level`)
) ENGINE=InnoDB DEFAULT CHARSET=latin1;

INSERT INTO `creature_classlevelstats` VALUES (1,13,17.35,542,0,500),(8,13,14.5,408,700,300),(1,16,30,400,0,700),(8,16,20,300,800,400),(1,20,40,500,0,900);

CREATE TABLE `creature` (
  `guid` int(10) unsigned NOT NULL,
  `id` int(10) unsigned NOT NULL DEFAULT '0',
  `id2` int(10) unsigned NOT NULL DEFAULT '0',
  `id3` int(10) unsigned NOT NULL DEFAULT '0',
  `id4` int(10) unsigned NOT NULL DEFAULT '0',
  `id5` int(10) unsigned NOT NULL DEFAULT '0',
  `map` smallint(5) unsigned NOT NULL DEFAULT '0',
  `position_x` float NOT NULL DEFAULT '0',
  `position_y` float NOT NULL DEFAULT '0',
  `position_z` float NOT NULL DEFAULT '0',
  `orientation` float NOT NULL DEFAULT '0',
  `spawntimesecsmin` int(10) unsigned NOT NULL DEFAULT '120',
  `patch_min` tinyint(3) unsigned NOT NULL DEFAULT '0',
  `patch_max` tinyint(3) unsigned NOT NULL DEFAULT '10',
  PRIMARY KEY (`guid`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8;

-- 1, 2, 10: Ragefire Chasm; 5: Deadmines; 6: Wailing Caverns, with a gap in its
-- alternates and a repeated one; 3 and 4: outside patch 10; 7: on no dungeon's map.
-- Rows 2 and 6 between them fill every alternate column, id2 to id5.
INSERT INTO `creature` VALUES (1,11517,0,0,0,0,389,-243.5,12.25,-20,3.11049,300,0,10),(2,11518,11519,0,11517,0,389,0.125,-1.50,-0,0,300,10,10),(3,11517,0,0,0,0,389,1,1,1,1,300,0,6),(4,11517,0,0,0,0,389,2,2,2,2,300,11,12);
INSERT INTO `creature` VALUES (5,11519,0,0,0,0,36,-9638.02,-3164.06,49.1948,6.28319,300,3,10),(6,3636,0,3637,0,3636,43,-200.5,11.75,-90,1.5,300,0,10),(7,721,0,0,0,0,0,-9652.37,-3236.17,48.6625,0,300,0,10),(10,11519,0,0,0,0,389,5,6,7,8,300,0,10);

CREATE TABLE `item_template` (
  `entry` int(10) unsigned NOT NULL DEFAULT '0',
  `patch` tinyint(3) unsigned NOT NULL DEFAULT '0',
  `class` tinyint(3) unsigned NOT NULL DEFAULT '0',
  `subclass` tinyint(3) unsigned NOT NULL DEFAULT '0',
  `name` varchar(255) NOT NULL DEFAULT '',
  `display_id` int(10) unsigned NOT NULL DEFAULT '0',
  `quality` tinyint(3) unsigned NOT NULL DEFAULT '0',
  `buy_price` int(10) unsigned NOT NULL DEFAULT '0',
  `sell_price` int(10) unsigned NOT NULL DEFAULT '0',
  `inventory_type` tinyint(3) unsigned NOT NULL DEFAULT '0',
  `allowable_class` mediumint(9) NOT NULL DEFAULT '-1',
  `allowable_race` mediumint(9) NOT NULL DEFAULT '-1',
  `item_level` tinyint(3) unsigned NOT NULL DEFAULT '0',
  `required_level` tinyint(3) unsigned NOT NULL DEFAULT '0',
  `stackable` smallint(5) unsigned NOT NULL DEFAULT '1',
  `random_property` mediumint(8) unsigned NOT NULL DEFAULT '0',
  `stat_type1` smallint(6) NOT NULL DEFAULT '0',
  `stat_value1` smallint(6) NOT NULL DEFAULT '0',
  `stat_type2` smallint(6) NOT NULL DEFAULT '0',
  `stat_value2` smallint(6) NOT NULL DEFAULT '0',
  `stat_type3` smallint(6) NOT NULL DEFAULT '0',
  `stat_value3` smallint(6) NOT NULL DEFAULT '0',
  `stat_type4` smallint(6) NOT NULL DEFAULT '0',
  `stat_value4` smallint(6) NOT NULL DEFAULT '0',
  `stat_type5` smallint(6) NOT NULL DEFAULT '0',
  `stat_value5` smallint(6) NOT NULL DEFAULT '0',
  `stat_type6` smallint(6) NOT NULL DEFAULT '0',
  `stat_value6` smallint(6) NOT NULL DEFAULT '0',
  `stat_type7` smallint(6) NOT NULL DEFAULT '0',
  `stat_value7` smallint(6) NOT NULL DEFAULT '0',
  `stat_type8` smallint(6) NOT NULL DEFAULT '0',
  `stat_value8` smallint(6) NOT NULL DEFAULT '0',
  `stat_type9` smallint(6) NOT NULL DEFAULT '0',
  `stat_value9` smallint(6) NOT NULL DEFAULT '0',
  `stat_type10` smallint(6) NOT NULL DEFAULT '0',
  `stat_value10` smallint(6) NOT NULL DEFAULT '0',
  `delay` smallint(6) NOT NULL DEFAULT '0',
  `dmg_min1` float NOT NULL DEFAULT '0',
  `dmg_max1` float NOT NULL DEFAULT '0',
  `dmg_type1` smallint(6) NOT NULL DEFAULT '0',
  `dmg_min2` float NOT NULL DEFAULT '0',
  `dmg_max2` float NOT NULL DEFAULT '0',
  `dmg_type2` smallint(6) NOT NULL DEFAULT '0',
  `dmg_min3` float NOT NULL DEFAULT '0',
  `dmg_max3` float NOT NULL DEFAULT '0',
  `dmg_type3` smallint(6) NOT NULL DEFAULT '0',
  `dmg_min4` float NOT NULL DEFAULT '0',
  `dmg_max4` float NOT NULL DEFAULT '0',
  `dmg_type4` smallint(6) NOT NULL DEFAULT '0',
  `dmg_min5` float NOT NULL DEFAULT '0',
  `dmg_max5` float NOT NULL DEFAULT '0',
  `dmg_type5` smallint(6) NOT NULL DEFAULT '0',
  `block` smallint(6) NOT NULL DEFAULT '0',
  `armor` smallint(6) NOT NULL DEFAULT '0',
  `holy_res` smallint(6) NOT NULL DEFAULT '0',
  `fire_res` smallint(6) NOT NULL DEFAULT '0',
  `nature_res` smallint(6) NOT NULL DEFAULT '0',
  `frost_res` smallint(6) NOT NULL DEFAULT '0',
  `shadow_res` smallint(6) NOT NULL DEFAULT '0',
  `arcane_res` smallint(6) NOT NULL DEFAULT '0',
  `spellid_1` mediumint(8) unsigned NOT NULL DEFAULT '0',
  `spelltrigger_1` tinyint(3) unsigned NOT NULL DEFAULT '0',
  `spellid_2` mediumint(8) unsigned NOT NULL DEFAULT '0',
  `spelltrigger_2` tinyint(3) unsigned NOT NULL DEFAULT '0',
  `spellid_3` mediumint(8) unsigned NOT NULL DEFAULT '0',
  `spelltrigger_3` tinyint(3) unsigned NOT NULL DEFAULT '0',
  `spellid_4` mediumint(8) unsigned NOT NULL DEFAULT '0',
  `spelltrigger_4` tinyint(3) unsigned NOT NULL DEFAULT '0',
  `spellid_5` mediumint(8) unsigned NOT NULL DEFAULT '0',
  `spelltrigger_5` tinyint(3) unsigned NOT NULL DEFAULT '0',
  `max_count` int(10) unsigned NOT NULL DEFAULT '0',
  `set_id` int(10) unsigned NOT NULL DEFAULT '0',
  PRIMARY KEY (`entry`,`patch`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8;

-- 14145: patch 5 is its row at patch 10. 40001-40038: one per row of spec 08 §3.4 and
-- each class and subclass. 40050-40056: one per skip rule. 40100-40107: see the loot.
INSERT INTO `item_template` VALUES (14145,0,2,7,'Cursed Felblade',220,1,0,0,13,-1,-1,1,1,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1000,1,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,9395,1,0,0,0,0,0,0,0,0,0,0),(14145,5,2,7,'Cursed Felblade',222,2,500,100,13,-1,-1,18,13,1,0,4,3,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,2600,16,31,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,18381,2,0,0,0,0,0,0,0,0,0,0),(14145,11,2,7,'Reforged Felblade',224,3,0,0,13,-1,-1,60,60,1,0,4,99,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,2000,100,200,0,0,0,0,0,0,0,0,0,0,0,0,0,0,99,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0);
INSERT INTO `item_template` VALUES (40001,0,4,1,'Fixture Hat',1,2,1000,250,1,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,161),(40002,0,4,0,'Fixture Pendant',1,3,0,100,2,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1,0),(40003,0,4,2,'Fixture Spaulders',1,2,0,0,3,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40004,0,4,3,'Fixture Hauberk',1,2,0,0,5,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40005,0,4,1,'Fixture Robe',1,2,0,0,20,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40006,0,4,4,'Fixture Girdle',1,2,0,0,6,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40007,0,4,1,'Fixture Pants',1,1,0,0,7,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40008,0,4,2,'Fixture Boots',1,1,0,0,8,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40009,0,4,3,'Fixture Bracers',1,0,0,0,9,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40010,0,4,4,'Fixture Gauntlets',1,4,0,0,10,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40011,0,4,0,'Fixture Ring',1,2,0,0,11,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40012,0,4,0,'Fixture Charm',1,2,0,0,12,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40013,0,4,1,'Fixture Cape',1,2,0,0,16,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40014,0,2,0,'Fixture Axe',1,2,0,0,13,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40015,0,2,7,'Fixture Sword',1,2,0,0,21,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40016,0,2,4,'Fixture Mace',1,2,0,0,13,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40017,0,2,13,'Fixture Fist',1,2,0,0,13,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40018,0,2,15,'Fixture Dagger',1,2,0,0,13,8,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40019,0,2,14,'Fixture Pick',1,2,0,0,13,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40020,0,2,1,'Fixture Greataxe',1,2,0,0,17,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40021,0,2,5,'Fixture Maul',1,2,0,0,17,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40022,0,2,6,'Fixture Halberd',1,2,0,0,17,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40023,0,2,8,'Fixture Greatsword',1,2,0,0,17,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40024,0,2,10,'Fixture Staff',1,2,0,0,17,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40025,0,2,17,'Fixture Spear',1,2,0,0,17,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40026,0,2,20,'Fixture Fishing Pole',1,2,0,0,17,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40027,0,4,6,'Fixture Shield',1,2,0,0,14,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40028,0,4,5,'Fixture Buckler',1,2,0,0,14,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40029,0,2,7,'Fixture Parrying Blade',1,2,0,0,22,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40030,0,4,0,'Fixture Orb',1,2,0,0,23,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40031,0,2,2,'Fixture Bow',1,2,0,0,15,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40032,0,2,3,'Fixture Gun',1,2,0,0,26,260,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40033,0,2,18,'Fixture Crossbow',1,2,0,0,26,1535,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40034,0,2,19,'Fixture Wand',1,2,0,0,26,31240,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40035,0,2,16,'Fixture Throwing Knife',1,1,0,0,25,-1,-1,10,5,200,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40036,0,4,7,'Fixture Libram',1,2,0,0,28,-1,690,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40037,0,4,8,'Fixture Idol',1,2,0,0,28,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40038,0,4,9,'Fixture Totem',1,2,0,0,28,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40050,0,4,0,'Fixture Shirt',1,1,0,0,4,-1,-1,1,1,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40051,0,4,0,'Fixture Tabard',1,1,0,0,19,-1,-1,1,1,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40052,0,1,0,'Fixture Bag',999,1,0,0,18,-1,-1,1,1,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40053,0,0,0,'Fixture Potion',1,1,0,0,0,-1,-1,1,1,5,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40054,0,6,2,'Fixture Arrow',1,1,0,0,24,-1,-1,1,1,200,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40055,0,2,7,'Fixture Legendary',1,5,0,0,13,-1,-1,1,1,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40056,0,4,1,'Fixture Gloves of the Monkey',1,2,0,0,10,-1,-1,1,1,1,587,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,7517,1,0,0,0,0,0,0,0,0,0,0),(40100,0,4,0,'Fixture Shared Band',1,2,0,0,11,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40101,0,4,0,'Fixture Shredder Gear',1,2,0,0,12,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40102,0,4,0,'Fixture Reached By No Kit',1,2,0,0,12,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40103,0,4,0,'Fixture In No Table',1,2,0,0,12,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40104,0,4,0,'Fixture Quest Band',1,2,0,0,11,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40105,0,4,0,'Fixture Nested Band',1,2,0,0,11,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40106,0,4,0,'Fixture Orphan Band',1,2,0,0,11,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40107,0,4,1,'Fixture Winter Hat',1,2,0,0,1,-1,-1,1,0,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0);
-- 40110: in no loot table, for fixtures/extra_items.txt.
INSERT INTO `item_template` VALUES (40110,0,4,0,'Fixture Extra Band',1,2,0,0,11,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0);
-- 7230, 14147, 6447: the real rows, for the worked examples through convert_item. 40060:
-- two damage pairs, one a school. 40061: every stat type and resistance, a repeated
-- and a negative stat, and an unknown type with no value.
INSERT INTO `item_template` VALUES (7230,0,2,5,'Smite\'s Mighty Hammer',19610,3,15515,3103,17,-1,-1,23,18,1,0,4,11,3,4,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,3500,55,83,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(14147,0,4,3,'Cavedweller Bracers',24982,2,1559,311,9,-1,-1,18,13,1,0,4,1,7,2,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,71,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(6447,0,4,6,'Worn Turtle Shell Shield',22805,1,2810,562,14,-1,-1,20,15,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,6,412,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40060,0,2,19,'Fixture Two School Wand',1,2,0,0,15,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1500,1.5,2.5,0,10.25,20.75,2,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0),(40061,0,4,0,'Fixture Every Stat Ring',1,2,0,0,11,-1,-1,10,5,1,0,0,10,1,20,3,1,4,2,5,3,6,4,7,5,7,-2,8,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,7,1,2,3,4,5,6,0,0,0,0,0,0,0,0,0,0,0,0);
-- 12998, 2879, 6461: the real rows of items with mapped equip spells, for the worked
-- examples. 40062: a spell in every slot, one per mapped field. 40063: a spell mapped
-- twice, one unmapped, a mapped one on use (no effect) and one on hit.
INSERT INTO `item_template` VALUES (2879,0,4,0,'Antipodean Rod',13109,3,15605,3121,23,-1,-1,22,17,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1600,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,7686,1,7700,1,0,0,0,0,0,0,0,0),(6461,0,4,1,'Slime-encrusted Pads',11946,3,5954,1190,3,-1,-1,27,22,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,34,0,0,0,0,0,0,18764,1,0,0,0,0,0,0,0,0,0,0),(12998,0,4,1,'Magician\'s Mantle',28651,3,5103,1020,3,-1,-1,25,20,1,0,5,9,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,32,0,0,0,0,0,0,9395,1,0,0,0,0,0,0,0,0,0,0),(40062,0,4,1,'Fixture Equip Cloak',1,2,1000,250,16,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,90001,1,90002,1,90003,1,18764,1,9395,1,0,0),(40063,0,4,1,'Fixture Spell Mix',1,2,1000,250,16,-1,-1,10,5,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,9395,1,7517,1,9395,0,18381,2,9395,1,0,0);

CREATE TABLE `creature_equip_template` (
  `entry` mediumint(8) unsigned NOT NULL DEFAULT '0',
  `probability` mediumint(8) unsigned NOT NULL DEFAULT '1',
  `item1` mediumint(8) unsigned NOT NULL DEFAULT '0',
  `item2` mediumint(8) unsigned NOT NULL DEFAULT '0',
  `item3` mediumint(8) unsigned NOT NULL DEFAULT '0',
  `patch_min` tinyint(3) unsigned NOT NULL DEFAULT '0',
  `patch_max` tinyint(3) unsigned NOT NULL DEFAULT '10'
) ENGINE=MyISAM DEFAULT CHARSET=utf8;

-- Oggleflint's 11517: the weighted row, one the highest chance beats, and one gone by patch 10.
INSERT INTO `creature_equip_template` VALUES (11517,2,14145,7230,0,0,10),(11517,0,40001,0,0,0,10),(11517,9,40002,0,0,0,9);

CREATE TABLE `item_display_info` (
  `ID` int(10) unsigned NOT NULL,
  `icon` varchar(255) NOT NULL DEFAULT ''
) ENGINE=InnoDB DEFAULT CHARSET=utf8;

-- 1 is what the made-up items use; 19610, 24982 and 22805 are the real rows of the
-- worked examples. Fixture Bag's 999 has no row: a skipped item needs no icon.
INSERT INTO `item_display_info` VALUES (13109,'INV_Wand_04'),(11946,'INV_Shoulder_05'),(28651,'INV_Shoulder_13'),(1,'INV_Misc_QuestionMark'),(220,'INV_Robe_02'),(222,'INV_Boots_01'),(224,''),(19610,'INV_Hammer_09'),(22805,'INV_Shield_21'),(24982,'INV_Bracer_07');

CREATE TABLE `spell_template` (
  `entry` smallint(5) unsigned NOT NULL DEFAULT '0',
  `build` smallint(4) unsigned NOT NULL DEFAULT '5875',
  `spellVisual1` int(4) unsigned NOT NULL DEFAULT '0'
) ENGINE=MyISAM DEFAULT CHARSET=utf8;

-- Renew, with a row from a build after 1.12.1 that must not be read.
INSERT INTO `spell_template` VALUES (139,4222,280),(139,6005,1);

CREATE TABLE `creature_loot_template` (
  `entry` int(10) unsigned NOT NULL DEFAULT '0',
  `item` int(10) unsigned NOT NULL DEFAULT '0',
  `ChanceOrQuestChance` float NOT NULL DEFAULT '100',
  `groupid` tinyint(3) unsigned NOT NULL DEFAULT '0',
  `mincountOrRef` mediumint(9) NOT NULL DEFAULT '1',
  `maxcount` tinyint(3) unsigned NOT NULL DEFAULT '1',
  `condition_id` mediumint(8) unsigned NOT NULL DEFAULT '0',
  `patch_min` tinyint(3) unsigned NOT NULL DEFAULT '0',
  `patch_max` tinyint(3) unsigned NOT NULL DEFAULT '10',
  PRIMARY KEY (`entry`,`item`,`patch_min`,`patch_max`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8;

-- 11517: an item, a quest row and a reference outside patch 10. 11518: the reference
-- holding every mapping and skip row, and a quest row. 642 (Deadmines) shares a band
-- with 11518 (Ragefire Chasm). 11519 has no kit, so its item is not exported. 642 also
-- has a condition, a count, 40300 whole and by group, and five references that end up
-- dropped: group 6 of 40300, 40301, 40302 and 40303, and group 3 of 40304. 11517's 40012
-- rounds to 0 bp. 642 also holds a winter hat alone in group 8 that only rolls during an
-- event, and 40300 group 8 the same hat beside a ring and a cape that rolls outside one
-- ([PROG-031]).
INSERT INTO `creature_loot_template` VALUES (11517,14145,0.05,0,1,1,0,0,10),(11517,40012,0.0007,0,1,1,0,0,10),(11517,14146,-100,0,1,1,0,0,10),(11517,30016,1.5,0,-30016,1,0,0,6),(11518,40000,5,0,-40000,1,0,0,10),(11518,40100,5,0,1,1,0,0,10),(11518,40104,-100,0,1,1,0,0,10),(642,40100,5,0,1,1,3,0,10),(642,40101,5,0,1,3,0,0,10),(642,40300,50,0,-40300,2,0,0,10),(642,40300,25,1,-40300,1,0,0,10),(642,40300,25,6,-40300,1,0,0,10),(642,40301,10,0,-40301,1,0,0,10),(642,40302,10,0,-40302,1,0,0,10),(642,40303,10,0,-40303,1,0,0,10),(642,40304,10,3,-40304,1,0,0,10),(11519,40102,5,0,1,1,0,0,10),(642,40107,100,8,1,1,110,0,10);

CREATE TABLE `reference_loot_template` (
  `entry` int(10) unsigned NOT NULL DEFAULT '0',
  `item` int(10) unsigned NOT NULL DEFAULT '0',
  `ChanceOrQuestChance` float NOT NULL DEFAULT '100',
  `groupid` tinyint(3) unsigned NOT NULL DEFAULT '0',
  `mincountOrRef` mediumint(9) NOT NULL DEFAULT '1',
  `maxcount` tinyint(3) unsigned NOT NULL DEFAULT '1',
  `condition_id` mediumint(8) unsigned NOT NULL DEFAULT '0',
  `patch_min` tinyint(3) unsigned NOT NULL DEFAULT '0',
  `patch_max` tinyint(3) unsigned NOT NULL DEFAULT '10',
  PRIMARY KEY (`entry`,`item`,`patch_min`,`patch_max`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8;

-- 40200 is a nested reference. 40300's groups: 1 equal, lost two, so 2500 each; 2 equal,
-- whole, so 0; 3 mixed, lost an explicit row, so 1000 and 3500 each; 4 explicit, lost
-- one; 5 a quest row's 40 %, so 3000 each; 6 all skipped; 7 lost one, 3333 each rounded
-- down. 40301 is only a skipped item, 40302 only a reference to it, 40303 has no rows.
-- 40304 has group 2 only, and its one reference asks for group 3.
INSERT INTO `reference_loot_template` VALUES (40000,12998,5,0,1,1,0,0,10),(40000,2879,5,0,1,1,0,0,10),(40000,6461,5,0,1,1,0,0,10),(40000,40062,5,0,1,1,0,0,10),(40000,40063,5,0,1,1,0,0,10),(30016,14145,0,0,1,1,0,0,10),(40000,7230,5,0,1,1,0,0,10),(40000,14147,5,0,1,1,0,0,10),(40000,6447,5,0,1,1,0,0,10),(40000,40060,5,0,1,1,0,0,10),(40000,40061,5,0,1,1,0,0,10),(40000,40001,5,0,1,1,0,0,10),(40000,40002,5,0,1,1,0,0,10),(40000,40003,5,0,1,1,0,0,10),(40000,40004,5,0,1,1,0,0,10),(40000,40005,5,0,1,1,0,0,10),(40000,40006,5,0,1,1,0,0,10),(40000,40007,5,0,1,1,0,0,10),(40000,40008,5,0,1,1,0,0,10),(40000,40009,5,0,1,1,0,0,10),(40000,40010,5,0,1,1,0,0,10),(40000,40011,5,0,1,1,0,0,10),(40000,40012,5,0,1,1,0,0,10),(40000,40013,5,0,1,1,0,0,10),(40000,40014,5,0,1,1,0,0,10),(40000,40015,5,0,1,1,0,0,10),(40000,40016,5,0,1,1,0,0,10),(40000,40017,5,0,1,1,0,0,10),(40000,40018,5,0,1,1,0,0,10),(40000,40019,5,0,1,1,0,0,10),(40000,40020,5,0,1,1,0,0,10),(40000,40021,5,0,1,1,0,0,10),(40000,40022,5,0,1,1,0,0,10),(40000,40023,5,0,1,1,0,0,10),(40000,40024,5,0,1,1,0,0,10),(40000,40025,5,0,1,1,0,0,10),(40000,40026,5,0,1,1,0,0,10),(40000,40027,5,0,1,1,0,0,10),(40000,40028,5,0,1,1,0,0,10),(40000,40029,5,0,1,1,0,0,10),(40000,40030,5,0,1,1,0,0,10),(40000,40031,5,0,1,1,0,0,10),(40000,40032,5,0,1,1,0,0,10),(40000,40033,5,0,1,1,0,0,10),(40000,40034,5,0,1,1,0,0,10),(40000,40035,5,0,1,1,0,0,10),(40000,40036,5,0,1,1,0,0,10),(40000,40037,5,0,1,1,0,0,10),(40000,40038,5,0,1,1,0,0,10),(40000,40050,5,0,1,1,0,0,10),(40000,40051,5,0,1,1,0,0,10),(40000,40052,5,0,1,1,0,0,10),(40000,40053,5,0,1,1,0,0,10),(40000,40054,5,0,1,1,0,0,10),(40000,40055,5,0,1,1,0,0,10),(40000,40056,5,0,1,1,0,0,10),(40000,40200,5,0,-40200,1,0,0,10),(40200,40105,5,0,1,1,0,0,10),(40300,40001,0,1,1,1,0,0,10),(40300,40002,0,1,1,1,0,0,10),(40300,40050,0,1,1,1,0,0,10),(40300,40051,0,1,1,1,0,0,10),(40300,40003,0,2,1,1,0,0,10),(40300,40004,0,2,1,1,0,0,10),(40300,40005,10,3,1,1,0,0,10),(40300,40052,20,3,1,1,0,0,10),(40300,40006,0,3,1,1,0,0,10),(40300,40007,0,3,1,1,0,0,10),(40300,40008,30,4,1,1,0,0,10),(40300,40053,30,4,1,1,0,0,10),(40300,40009,-40,5,1,1,0,0,10),(40300,40010,0,5,1,1,0,0,10),(40300,40011,0,5,1,1,0,0,10),(40300,40054,0,6,1,1,0,0,10),(40300,40055,0,6,1,1,0,0,10),(40300,40013,0,7,1,1,0,0,10),(40300,40014,0,7,1,1,0,0,10),(40300,40056,0,7,1,1,0,0,10),(40301,40050,5,0,1,1,0,0,10),(40302,40301,5,0,-40301,1,0,0,10),(40304,40106,0,2,1,1,0,0,10),(40300,40107,0,8,1,1,110,0,10),(40300,40011,0,8,1,1,0,0,10),(40300,40013,0,8,1,1,109,0,10);

-- [PROG-031] cut down from the pinned dump. 3 is not an event; 110 needs event 2 (Winter
-- Veil) on, so its rows never roll; 109 needs event 12 off (flags 1), so its rows always do.
CREATE TABLE `conditions` (
  `condition_entry` mediumint(8) unsigned NOT NULL AUTO_INCREMENT COMMENT 'Identifier',
  `type` tinyint(3) NOT NULL DEFAULT '0' COMMENT 'Type of the condition',
  `value1` int(11) NOT NULL DEFAULT '0' COMMENT 'data field one for the condition',
  `value2` int(11) NOT NULL DEFAULT '0' COMMENT 'data field two for the condition',
  `value3` int(11) NOT NULL DEFAULT '0' COMMENT 'data field three for the condition',
  `value4` int(11) NOT NULL DEFAULT '0' COMMENT 'data field four for the condition',
  `flags` tinyint(3) unsigned NOT NULL DEFAULT '0' COMMENT 'general condition flags',
  PRIMARY KEY (`condition_entry`)
);
INSERT INTO `conditions` VALUES (3,6,469,0,0,0,0),(109,12,12,0,0,0,1),(110,12,2,0,0,0,0);
