from dataclasses import dataclass
from bson import ObjectId
import pymongo
from ordering.infrastructure.mongo import client
from ..application.place_order import place_order
