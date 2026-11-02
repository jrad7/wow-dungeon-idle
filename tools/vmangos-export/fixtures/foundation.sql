-- Test fixture for the dump reader, in mysqldump's format. Hand-written rows:
-- the column lists are cut down from the pinned dump's CREATE TABLEs, and the
-- values exercise the parser, the patch filter and the export stages. Spec 09 §13.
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
  KEY `idx_name` (`name`),
  PRIMARY KEY (`entry`,`patch`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8;

-- 11517: its patch 10 row differs from every other in level and display. 11518: its
-- first display is the second column, with a scale, and it casts. 642: no spawn, and
-- its name has an apostrophe. 11519: spawned, with no kit in fixtures/creature_kits.json.
INSERT INTO `creature_template` VALUES (11517,0,'Oggleflint',NULL,10,10,1,0,0,0,0,0,0,0,7,0,1,1,2.5,1,1,1.7,0,2000),(11517,7,'Oggleflint',NULL,12,12,2,0,0,0,0,0,0,0,7,0,1,1,3.25,1,1,1.7,0,2000),(11517,10,'Oggleflint','Rageclaw\'s \"Boss\"',16,16,11611,0,0,0,0,0,0,0,7,1,1,2,3.75,1,1,1.7,0,2000),(11517,11,'Future Oggleflint',NULL,60,60,3,0,0,0,0,0,0,0,7,1,1,2,9,1,1,1.7,0,2000),(11518,3,'Jergosh, (the) Invoker',NULL,15,16,0,11429,11430,0,0,1.5,0,0,7,1,8,1.33335,1.005,2,1,1.7,0,1500);
INSERT INTO `creature_template` VALUES (11519,0,'Bazzalan',NULL,16,16,2007,0,0,0,0,0,0,0,7,1,1,2,1,1,1,1,0,2000),(11520,12,'Only After Vanilla',NULL,1,1,1,0,0,0,0,0,0,0,7,0,1,1,1,1,1,1,0,2000),(642,0,'Sneed\'s Shredder',NULL,20,20,1269,0,0,0,1.25,0,0,0,9,0,1,2,1,1,1,1,0,2000);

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
  `name` varchar(255) NOT NULL DEFAULT '',
  `display_id` int(10) unsigned NOT NULL DEFAULT '0',
  PRIMARY KEY (`entry`,`patch`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8;

INSERT INTO `item_template` VALUES (14145,0,'Cursed Felblade',220),(14145,5,'Cursed Felblade',222),(14145,11,'Reforged Felblade',224);

CREATE TABLE `item_display_info` (
  `ID` int(10) unsigned NOT NULL,
  `icon` varchar(255) NOT NULL DEFAULT ''
) ENGINE=InnoDB DEFAULT CHARSET=utf8;

INSERT INTO `item_display_info` VALUES (220,'INV_Robe_02'),(222,'INV_Boots_01'),(224,'');

CREATE TABLE `creature_loot_template` (
  `entry` int(10) unsigned NOT NULL DEFAULT '0',
  `item` int(10) unsigned NOT NULL DEFAULT '0',
  `ChanceOrQuestChance` float NOT NULL DEFAULT '100',
  `mincountOrRef` mediumint(9) NOT NULL DEFAULT '1',
  `patch_min` tinyint(3) unsigned NOT NULL DEFAULT '0',
  `patch_max` tinyint(3) unsigned NOT NULL DEFAULT '10',
  PRIMARY KEY (`entry`,`item`,`patch_min`,`patch_max`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8;

INSERT INTO `creature_loot_template` VALUES (11517,14145,0.05,1,0,10),(11517,14146,-100,1,0,10),(11517,30016,1.5,-30016,0,6);

CREATE TABLE `reference_loot_template` (
  `entry` int(10) unsigned NOT NULL DEFAULT '0',
  `item` int(10) unsigned NOT NULL DEFAULT '0',
  `ChanceOrQuestChance` float NOT NULL DEFAULT '100',
  `patch_min` tinyint(3) unsigned NOT NULL DEFAULT '0',
  `patch_max` tinyint(3) unsigned NOT NULL DEFAULT '10',
  PRIMARY KEY (`entry`,`item`,`patch_min`,`patch_max`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8;

INSERT INTO `reference_loot_template` VALUES (30016,14145,0,0,10);
